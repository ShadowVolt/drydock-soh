// SPDX-License-Identifier: MIT
// WebGL2 instanced multi-archetype actor renderer for Preview (OSM API 1.3).
// Supports:
//  - multi-species DNA3 figures with 5 outfit kinds (vanilla VacSuit.png + Vac<N>Helmet.png
//    for Vacsuit/Armor; third-party body overrides keep Vac<N>Helmet.png on PA skulls;
//    4-column organic sheets shift U by skin_family * 0.25 with *_mask.png scoped to wear > 0),
//  - skeletal .osmm v2 GPU skinning (up to 64 joints per rig),
//  - binary .osma v1 clip parsing, quaternion-slerp crossfading, pivot-corrected head aim,
//    hierarchical rig skinning (world[parent] * local * invBind), and live animated hand props,
//  - pooled prop meshes and scratch matrices (zero per-frame allocations),
//  - 96 MiB archetype VRAM budget enforcement, and
//  - active actorId -> position tracking for 3D-projected speech bubbles & dialogue range checks.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { PREVIEW_BONES, type FigureArchetypeOut, type PreviewBody, type PreviewOutfitKind } from '@drydock-soh/core-rs';
import type { FigureArchetypeAnswer } from '../../shared/doc-protocol';
import { MAX_ARCHETYPE_VRAM_BYTES, MAX_OSMM_JOINTS } from '../../shared/mods/limits';
import { parseOsma, type OsmaClipData } from '../../shared/mods/osma';
import type { ModActorBatchCmd, ModActorInstance } from '../../shared/mods/protocol';
import { parseOsmmV2, type OsmmV2Joint, type OsmmV2MeshData } from '../mods/osmm-mesh';
import { pixelTexture } from '../view/game-pictures';
import { aboardUniforms } from '../view/room-light';
import type { ShipScene } from '../view/ship-scene';
import { ACTOR_ROW, skinMesh } from './figure-material';
import { layActorRow } from './people';

const OSM_FRAME_SHIP = 1;
const DOMINANT_HAND_BONE = 26; // Right hand slot in DhDNA 61-bone table (left: 23..25, right: 26..28).
const RIG_ROW = MAX_OSMM_JOINTS * 3 + 4;
const MIN_BONE_SCALE = 1e-4;
const HALF_PI = Math.PI * 0.5;

/* ---- TRS interpolation, head aim, and hierarchical skinning ---- */

function writeIdentity3x4(out: Float32Array, off: number): void {
  out[off] = 1; out[off + 1] = 0; out[off + 2] = 0; out[off + 3] = 0;
  out[off + 4] = 0; out[off + 5] = 1; out[off + 6] = 0; out[off + 7] = 0;
  out[off + 8] = 0; out[off + 9] = 0; out[off + 10] = 1; out[off + 11] = 0;
}

/** Sanitizes a row-major `3x4` bone matrix matching `core-rs/rust/src/figure/osma.rs` (`sanitize_bone`). */
function sanitizeBone(src: ArrayLike<number>, so: number, out: Float32Array, oo: number): void {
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

function mul3x4(a: ArrayLike<number>, ao: number, b: ArrayLike<number>, bo: number, out: Float32Array, oo: number): void {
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

function interpolate3x4(a: ArrayLike<number>, ao: number, b: ArrayLike<number>, bo: number, t: number, out: Float32Array, oo: number): void {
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

function trsTo3x4(jt: OsmmV2Joint, out: Float32Array, oo: number): void {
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

function frameBlend(clip: OsmaClipData, phase: number): readonly [number, number, number] {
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

function sampleClipJoint(clip: OsmaClipData, f0: number, f1: number, t: number, j: number, out: Float32Array, oo: number): void {
  const jc = clip.jointCount;
  const ao = (f0 * jc + j) * 12;
  const bo = (f1 * jc + j) * 12;
  interpolate3x4(clip.poses, ao, clip.poses, bo, t, out, oo);
}

function rotateBoneAboutPivot(
  bones: Float32Array,
  idx: number,
  rot: readonly number[],
  pivotX: number,
  pivotY: number,
  pivotZ: number,
): void {
  const o = idx * 12;
  const b00 = bones[o]!, b01 = bones[o + 1]!, b02 = bones[o + 2]!, b03 = bones[o + 3]!;
  const b10 = bones[o + 4]!, b11 = bones[o + 5]!, b12 = bones[o + 6]!, b13 = bones[o + 7]!;
  const b20 = bones[o + 8]!, b21 = bones[o + 9]!, b22 = bones[o + 10]!, b23 = bones[o + 11]!;
  const l00 = rot[0]!, l01 = rot[1]!, l02 = rot[2]!;
  const l10 = rot[3]!, l11 = rot[4]!, l12 = rot[5]!;
  const l20 = rot[6]!, l21 = rot[7]!, l22 = rot[8]!;
  const dx = b03 - pivotX;
  const dy = b13 - pivotY;
  const dz = b23 - pivotZ;
  bones[o] = l00 * b00 + l01 * b10 + l02 * b20;
  bones[o + 1] = l00 * b01 + l01 * b11 + l02 * b21;
  bones[o + 2] = l00 * b02 + l01 * b12 + l02 * b22;
  bones[o + 3] = pivotX + l00 * dx + l01 * dy + l02 * dz;
  bones[o + 4] = l10 * b00 + l11 * b10 + l12 * b20;
  bones[o + 5] = l10 * b01 + l11 * b11 + l12 * b21;
  bones[o + 6] = l10 * b02 + l11 * b12 + l12 * b22;
  bones[o + 7] = pivotY + l10 * dx + l11 * dy + l12 * dz;
  bones[o + 8] = l20 * b00 + l21 * b10 + l22 * b20;
  bones[o + 9] = l20 * b01 + l21 * b11 + l22 * b21;
  bones[o + 10] = l20 * b02 + l21 * b12 + l22 * b22;
  bones[o + 11] = pivotZ + l20 * dx + l21 * dy + l22 * dz;
}

function transformBonePoint(bones: Float32Array, idx: number, p: readonly [number, number, number]): readonly [number, number, number] {
  const o = idx * 12;
  const px = p[0];
  const py = p[1];
  const pz = p[2];
  return [
    bones[o]! * px + bones[o + 1]! * py + bones[o + 2]! * pz + bones[o + 3]!,
    bones[o + 4]! * px + bones[o + 5]! * py + bones[o + 6]! * pz + bones[o + 7]!,
    bones[o + 8]! * px + bones[o + 9]! * py + bones[o + 10]! * pz + bones[o + 11]!,
  ];
}

/**
 * Applies additive head yaw/pitch around transformed rest-frame head and optional neck pivots
 * (`seated === true` leaves bones untouched), matching `core-rs/rust/src/figure/osma.rs` (`apply_head_aim_about`).
 */
export function applyHeadAim(
  bones: Float32Array,
  yawRaw: number,
  pitchRaw: number,
  seated: boolean,
  headPivotRest: readonly [number, number, number],
  neckPivotRest: readonly [number, number, number] | null,
): void {
  if (seated) return;
  const yaw = Number.isFinite(yawRaw) ? Math.max(-HALF_PI, Math.min(HALF_PI, yawRaw)) : 0;
  const pitch = Number.isFinite(pitchRaw) ? Math.max(-HALF_PI, Math.min(HALF_PI, pitchRaw)) : 0;
  if (yaw === 0 && pitch === 0) return;
  let headPitch = pitch;
  if (neckPivotRest !== null && pitch !== 0) {
    const cp = Math.cos(pitch * 0.25);
    const sp = Math.sin(pitch * 0.25);
    const neckRot = [1, 0, 0, 0, cp, -sp, 0, sp, cp];
    const [npx, npy, npz] = transformBonePoint(bones, 8, neckPivotRest);
    sanitizeBone(bones, 8 * 12, bones, 8 * 12);
    sanitizeBone(bones, 7 * 12, bones, 7 * 12);
    rotateBoneAboutPivot(bones, 8, neckRot, npx, npy, npz);
    rotateBoneAboutPivot(bones, 7, neckRot, npx, npy, npz);
    headPitch = pitch * 0.75;
  }
  const cy = Math.cos(yaw);
  const sy = Math.sin(yaw);
  const cp = Math.cos(headPitch);
  const sp = Math.sin(headPitch);
  // rotZ(yaw) * rotX(headPitch)
  const aim = [cy, -sy * cp, sy * sp, sy, cy * cp, -cy * sp, 0, sp, cp];
  const [hpx, hpy, hpz] = transformBonePoint(bones, 7, headPivotRest);
  sanitizeBone(bones, 7 * 12, bones, 7 * 12);
  rotateBoneAboutPivot(bones, 7, aim, hpx, hpy, hpz);
}

/* ---- Shaders ---- */

const RIG_VERTEX = /* glsl */ `
attribute vec4 boneIndex;
attribute vec4 boneWeight;
uniform highp sampler2D rigData;
varying vec3 vP;
varying vec3 vN;
varying vec2 vUv;
varying vec4 vLight;

vec4 rigCell(int x) { return texelFetch(rigData, ivec2(x, gl_InstanceID), 0); }

void main() {
  vec3 p = vec3(0.0);
  vec3 n = vec3(0.0);
  for (int i = 0; i < 4; i++) {
    float w = boneWeight[i];
    if (w <= 0.0) continue;
    int b = int(boneIndex[i] + 0.5) * 3;
    vec4 rx = rigCell(b);
    vec4 ry = rigCell(b + 1);
    vec4 rz = rigCell(b + 2);
    p += w * vec3(dot(rx, vec4(position, 1.0)), dot(ry, vec4(position, 1.0)), dot(rz, vec4(position, 1.0)));
    n += w * vec3(dot(rx.xyz, normal), dot(ry.xyz, normal), dot(rz.xyz, normal));
  }
  vec4 px = rigCell(${MAX_OSMM_JOINTS * 3});
  vec4 py = rigCell(${MAX_OSMM_JOINTS * 3 + 1});
  vec4 pz = rigCell(${MAX_OSMM_JOINTS * 3 + 2});
  vec4 eye = modelViewMatrix * vec4(dot(px, vec4(p, 1.0)), dot(py, vec4(p, 1.0)), dot(pz, vec4(p, 1.0)), 1.0);
  vP = eye.xyz;
  vN = normalize(mat3(modelViewMatrix) * vec3(dot(px.xyz, n), dot(py.xyz, n), dot(pz.xyz, n)));
  vUv = uv;
  vLight = rigCell(${MAX_OSMM_JOINTS * 3 + 3});
  gl_Position = projectionMatrix * eye;
}
`;

const RIG_FRAGMENT = /* glsl */ `
uniform sampler2D rigMap;
uniform vec3 alSunAt;
uniform vec3 alSunColour;
varying vec3 vP;
varying vec3 vN;
varying vec2 vUv;
varying vec4 vLight;

void main() {
  vec4 c = texture2D(rigMap, vUv);
  if (c.a < 0.15) discard;
  vec3 N = normalize(vN);
  float ndl = max(0.0, dot(N, alSunAt));
  vec3 light = vLight.rgb * 0.5 + vLight.rgb * 0.5 * (N.z * 0.5 + 0.5) + alSunColour * vLight.a * ndl;
  gl_FragColor = vec4(c.rgb * min(clamp(light, 0.0, 1.2), 1.5), 1.0);
}
`;

/* ---- Outfit texture routing ---- */

export interface OutfitRenderSpec {
  readonly bodyClothesFile: string;
  readonly helmetClothesFile: string;
  readonly maskFile: string;
  readonly clothesOffsetX: number;
  readonly useAccentMask: boolean;
}

const ORGANIC_FILES: Readonly<Partial<Record<PreviewOutfitKind, string>>> = {
  0: 'outfit_civilian.png',
  1: 'outfit_uniform.png',
  4: 'outfit_workwear.png',
};

const ORGANIC_MASKS: Readonly<Partial<Record<PreviewOutfitKind, string>>> = {
  0: 'outfit_civilian_mask.png',
  1: 'outfit_uniform_mask.png',
  4: 'outfit_workwear_mask.png',
};

/** Matches `core-rs/rust/src/figure/mod.rs` `skin_family_of`: `0=Skin (2,7)`, `1=Exo (0,5)`, `2=Scales (1,6)`, `3=FurFeathers (3,4)`. */
export function skinFamilyOf(skinType: number): number {
  switch (skinType & 7) {
    case 2:
    case 7:
      return 0;
    case 0:
    case 5:
      return 1;
    case 1:
    case 6:
      return 2;
    default:
      return 3;
  }
}

/**
 * Resolves textures and UV offset mode for an API 1.3 outfit:
 *  - Vacsuit (2) / Armor (3) default to vanilla `VacSuit.png` (body/neck) + `Vac<skinType>Helmet.png` (PA skull)
 *    with `useAccentMask = false`. Third-party body overrides keep `Vac<skinType>Helmet.png` on `pa_helmet`
 *    so PA helmet UVs never get mapped onto torso textures.
 *  - Organic outfits (0, 1, 4) shift U by `skinFamily * 0.25` and tint clothed sub-meshes via `*_mask.png`.
 */
export function resolveOutfitRenderSpec(
  outfitKind: PreviewOutfitKind,
  skinType: number,
  outfitTexOverride?: string | null,
  maskOverride?: string | null,
): OutfitRenderSpec {
  const safeSkin = Math.max(0, Math.min(7, skinType | 0));
  const skinFamily = skinFamilyOf(safeSkin);
  const hasOverride = typeof outfitTexOverride === 'string' && outfitTexOverride.length > 0;

  if (outfitKind === 2 || outfitKind === 3) {
    const vanillaHelmet = `Vac${safeSkin}Helmet.png`;
    if (hasOverride) {
      const mask = typeof maskOverride === 'string' ? maskOverride : '';
      return {
        bodyClothesFile: outfitTexOverride!,
        helmetClothesFile: vanillaHelmet,
        maskFile: mask,
        clothesOffsetX: 0,
        useAccentMask: mask.length > 0,
      };
    }
    return {
      bodyClothesFile: 'VacSuit.png',
      helmetClothesFile: vanillaHelmet,
      maskFile: '',
      clothesOffsetX: 0,
      useAccentMask: false,
    };
  }

  const bodyFile = hasOverride ? outfitTexOverride! : (ORGANIC_FILES[outfitKind] ?? 'outfit_civilian.png');
  const maskFile = typeof maskOverride === 'string' && maskOverride.length > 0
    ? maskOverride
    : (ORGANIC_MASKS[outfitKind] ?? '');
  return {
    bodyClothesFile: bodyFile,
    helmetClothesFile: bodyFile,
    maskFile,
    clothesOffsetX: skinFamily * 0.25,
    useAccentMask: maskFile.length > 0,
  };
}

export function estimateArchetypeVramBytes(
  pictures: Readonly<Record<string, Pick<api.GamePicture, 'w' | 'h'>>>,
  extraMeshBytes = 0,
): number {
  let total = Math.max(0, extraMeshBytes);
  for (const pic of Object.values(pictures)) {
    total += Math.max(0, pic.w) * Math.max(0, pic.h) * 4;
  }
  return total;
}

/* ---- Actor manager ---- */

function writeLocalAboutPivot(
  delta: ArrayLike<number>,
  doff: number,
  px: number,
  py: number,
  pz: number,
  out: Float32Array,
  oo: number,
): void {
  const d00 = delta[doff]!, d01 = delta[doff + 1]!, d02 = delta[doff + 2]!, tx = delta[doff + 3]!;
  const d10 = delta[doff + 4]!, d11 = delta[doff + 5]!, d12 = delta[doff + 6]!, ty = delta[doff + 7]!;
  const d20 = delta[doff + 8]!, d21 = delta[doff + 9]!, d22 = delta[doff + 10]!, tz = delta[doff + 11]!;
  out[oo] = d00; out[oo + 1] = d01; out[oo + 2] = d02;
  out[oo + 3] = px + tx - (d00 * px + d01 * py + d02 * pz);
  out[oo + 4] = d10; out[oo + 5] = d11; out[oo + 6] = d12;
  out[oo + 7] = py + ty - (d10 * px + d11 * py + d12 * pz);
  out[oo + 8] = d20; out[oo + 9] = d21; out[oo + 10] = d22;
  out[oo + 11] = pz + tz - (d20 * px + d21 * py + d22 * pz);
}

const tmpLocalMatA = new Float32Array(12);
const tmpLocalMatB = new Float32Array(12);
const tmpLocalMatC = new Float32Array(12);
const tmpWorldRoot = new Float32Array(12);
const tmpWorldSpine = new Float32Array(12);
const tmpWorldChest = new Float32Array(12);
const tmpWorldNeck = new Float32Array(12);
const tmpMorphRoot = new Float32Array(12);
const tmpMorphSpine = new Float32Array(12);
const tmpMorphChest = new Float32Array(12);
const tmpMorphTail = new Float32Array(12);
const tmpMorphPrevTail = new Float32Array(12);
const tmpMorphArm = new Float32Array(12);
const tmpMorphThigh = new Float32Array(12);
const tmpMorphCalf = new Float32Array(12);
const tmpMorphFoot = new Float32Array(12);
const tmpMorphHead2 = new Float32Array(12);
const tmpMorphZOff = new Float32Array(12);

const NATIVE_POSE_COUNT = 5;
const NATIVE_POSE_SLOT: Readonly<Record<string, number>> = {
  walk: 0,
  carry: 0,
  run: 1,
  sit: 2,
  sit_eat: 2,
  work_kneel: 3,
  brace: 3,
  cower: 3,
  sleep: 4,
};

function normalizeClipSemanticName(clipName?: string): string {
  if (!clipName) return '';
  let stem = clipName.split(/[\\/]/).pop() ?? '';
  stem = stem.toLowerCase();
  if (stem.endsWith('.osma')) stem = stem.slice(0, -5);
  if (stem.startsWith('anim_')) stem = stem.slice(5);
  return stem;
}

function dampDeltaRotation(src: ArrayLike<number>, so: number, rotScale: number, out: Float32Array, oo: number): void {
  const k = Math.max(0, Math.min(1, rotScale));
  let m00 = 1 + (src[so]! - 1) * k, m01 = src[so + 1]! * k, m02 = src[so + 2]! * k;
  let m10 = src[so + 4]! * k, m11 = 1 + (src[so + 5]! - 1) * k, m12 = src[so + 6]! * k;
  let m20 = src[so + 8]! * k, m21 = src[so + 9]! * k, m22 = 1 + (src[so + 10]! - 1) * k;
  let l0 = Math.hypot(m00, m10, m20);
  if (!Number.isFinite(l0) || l0 < 1e-5) { m00 = 1; m10 = 0; m20 = 0; l0 = 1; }
  m00 /= l0; m10 /= l0; m20 /= l0;
  const dot01 = m00 * m01 + m10 * m11 + m20 * m21;
  m01 -= dot01 * m00; m11 -= dot01 * m10; m21 -= dot01 * m20;
  let l1 = Math.hypot(m01, m11, m21);
  if (!Number.isFinite(l1) || l1 < 1e-5) { m01 = 0; m11 = 1; m21 = 0; l1 = 1; }
  m01 /= l1; m11 /= l1; m21 /= l1;
  m02 = m10 * m21 - m20 * m11;
  m12 = m20 * m01 - m00 * m21;
  m22 = m00 * m11 - m10 * m01;
  out[oo] = m00; out[oo + 1] = m01; out[oo + 2] = m02; out[oo + 3] = src[so + 3]!;
  out[oo + 4] = m10; out[oo + 5] = m11; out[oo + 6] = m12; out[oo + 7] = src[so + 7]!;
  out[oo + 8] = m20; out[oo + 9] = m21; out[oo + 10] = m22; out[oo + 11] = src[so + 11]!;
}

function writeRotZ3x4(angleRad: number, out: Float32Array, oo: number): void {
  const c = Math.cos(angleRad);
  const s = Math.sin(angleRad);
  out[oo] = c; out[oo + 1] = -s; out[oo + 2] = 0; out[oo + 3] = 0;
  out[oo + 4] = s; out[oo + 5] = c; out[oo + 6] = 0; out[oo + 7] = 0;
  out[oo + 8] = 0; out[oo + 9] = 0; out[oo + 10] = 1; out[oo + 11] = 0;
}

function writeRotX3x4(angleRad: number, out: Float32Array, oo: number): void {
  const c = Math.cos(angleRad);
  const s = Math.sin(angleRad);
  out[oo] = 1; out[oo + 1] = 0; out[oo + 2] = 0; out[oo + 3] = 0;
  out[oo + 4] = 0; out[oo + 5] = c; out[oo + 6] = -s; out[oo + 7] = 0;
  out[oo + 8] = 0; out[oo + 9] = s; out[oo + 10] = c; out[oo + 11] = 0;
}

interface MorphologyState {
  readonly legPairs: number;
  readonly armPairs: number;
  readonly hasWings: boolean;
  readonly hasArms: boolean;
  readonly tailCount: number;
  readonly shelled: boolean;
  readonly torsoThick: number;
  readonly backUpRad: number;
  readonly isUprightBiped: boolean;
}

function composeCanonicalFkDeltas(
  deltas: Float32Array,
  pivots: Float32Array,
  hipHeight: number,
  torsoBack: number,
  torsoWaist: number,
  neckCount: number,
  headCount: number,
  chestPivot: readonly [number, number, number],
  morph: MorphologyState,
  worldOut: Float32Array,
): void {
  for (let b = 0; b < PREVIEW_BONES; b++) writeIdentity3x4(worldOut, b * 12);

  const hipRatio = Math.max(0.15, Math.min(2.5, hipHeight / 2.86));
  const minClearance = Math.max(0.20, morph.torsoThick * 0.5);
  const maxDrop = Math.max(0, hipHeight - minClearance);
  const uprightFactor = torsoBack === 0 ? 0 : Math.max(0, Math.min(1, (morph.backUpRad - 0.35) / 0.85));
  const spinePitchScale = 0.25 + 0.75 * uprightFactor;

  dampDeltaRotation(deltas, 0, spinePitchScale, tmpMorphRoot, 0);
  tmpMorphRoot[3] = tmpMorphRoot[3]! * hipRatio;
  tmpMorphRoot[7] = tmpMorphRoot[7]! * hipRatio;
  tmpMorphRoot[11] = Math.max(-maxDrop, tmpMorphRoot[11]! * hipRatio);

  dampDeltaRotation(deltas, 12, spinePitchScale, tmpMorphSpine, 0);
  tmpMorphSpine[3] = 0; tmpMorphSpine[7] = 0; tmpMorphSpine[11] = 0;
  dampDeltaRotation(deltas, 24, spinePitchScale, tmpMorphChest, 0);
  tmpMorphChest[3] = 0; tmpMorphChest[7] = 0; tmpMorphChest[11] = 0;

  // Pelvis (0) -> spine (1) -> chest (2)
  writeLocalAboutPivot(tmpMorphRoot, 0, 0, 0, hipHeight, tmpWorldRoot, 0);
  if (torsoBack === 0) {
    tmpWorldSpine.set(tmpWorldRoot);
    tmpWorldChest.set(tmpWorldRoot);
  } else {
    writeLocalAboutPivot(tmpMorphSpine, 0, 0, 0, hipHeight, tmpLocalMatA, 0);
    mul3x4(tmpWorldRoot, 0, tmpLocalMatA, 0, tmpWorldSpine, 0);
    writeLocalAboutPivot(tmpMorphChest, 0, chestPivot[0], chestPivot[1], chestPivot[2], tmpLocalMatA, 0);
    mul3x4(tmpWorldSpine, 0, tmpLocalMatA, 0, tmpWorldChest, 0);
  }

  for (let k = 0; k < Math.min(torsoBack, 7); k++) {
    const src = k >= torsoWaist ? tmpWorldRoot : k === torsoWaist - 1 && torsoWaist > 1 ? tmpWorldSpine : tmpWorldChest;
    worldOut.set(src, k * 12);
  }
  for (let k = Math.min(torsoBack, 7); k < 7; k++) {
    worldOut.set(tmpWorldRoot, k * 12);
  }

  // Hierarchical tail chain (17..22) with damped counterbalance yaw (plus slither ripple when legless)
  const rootYaw = Math.atan2(tmpMorphRoot[4]!, tmpMorphRoot[0]!);
  const tailLen = Math.min(morph.tailCount, 6);
  if (tailLen === 0) {
    for (let k = 0; k < 6; k++) worldOut.set(tmpWorldRoot, (17 + k) * 12);
  } else {
    tmpMorphPrevTail.set(tmpWorldRoot);
    const legDrive = Math.atan2(deltas[43 * 12 + 9]!, deltas[43 * 12 + 10]!);
    for (let k = 0; k < 6; k++) {
      if (k < tailLen) {
        const ti = 17 + k;
        let sway = -rootYaw * (0.35 / tailLen);
        if (morph.legPairs === 0) sway += Math.sin(k * 0.85) * legDrive * 0.35;
        writeRotZ3x4(Math.max(-0.35, Math.min(0.35, sway)), tmpMorphTail, 0);
        writeLocalAboutPivot(tmpMorphTail, 0, pivots[ti * 3]!, pivots[ti * 3 + 1]!, pivots[ti * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(tmpMorphPrevTail, 0, tmpLocalMatA, 0, worldOut, ti * 12);
        tmpMorphPrevTail.set(worldOut.subarray(ti * 12, (ti + 1) * 12));
      } else {
        worldOut.set(tmpMorphPrevTail, (17 + k) * 12);
      }
    }
  }

  // Heads & necks (slots 7..11, 12..16)
  for (let h = 0; h < Math.min(headCount, 2); h++) {
    const headSlot = h === 0 ? 7 : 12;
    const neckBase = headSlot + 1;
    const clampedNeck = Math.min(neckCount, 4);
    if (clampedNeck === 0) {
      tmpWorldNeck.set(tmpWorldChest);
    } else {
      const npIdx = headSlot + clampedNeck;
      const npx = pivots[npIdx * 3]!, npy = pivots[npIdx * 3 + 1]!, npz = pivots[npIdx * 3 + 2]!;
      writeLocalAboutPivot(deltas, 8 * 12, npx, npy, npz, tmpLocalMatA, 0);
      writeLocalAboutPivot(deltas, 9 * 12, npx, npy, npz, tmpLocalMatB, 0);
      mul3x4(tmpLocalMatB, 0, tmpLocalMatA, 0, tmpLocalMatC, 0);
      mul3x4(tmpWorldChest, 0, tmpLocalMatC, 0, tmpWorldNeck, 0);
      for (let n = 0; n < clampedNeck; n++) {
        worldOut.set(tmpWorldNeck, (neckBase + n) * 12);
      }
    }
    const hpx = pivots[headSlot * 3]!, hpy = pivots[headSlot * 3 + 1]!, hpz = pivots[headSlot * 3 + 2]!;
    if (h === 0) {
      writeLocalAboutPivot(deltas, 7 * 12, hpx, hpy, hpz, tmpLocalMatA, 0);
    } else {
      dampDeltaRotation(deltas, 7 * 12, 0.75, tmpMorphHead2, 0);
      writeRotZ3x4(-0.14, tmpMorphZOff, 0);
      mul3x4(tmpMorphZOff, 0, tmpMorphHead2, 0, tmpLocalMatB, 0);
      writeLocalAboutPivot(tmpLocalMatB, 0, hpx, hpy, hpz, tmpLocalMatA, 0);
    }
    mul3x4(tmpWorldNeck, 0, tmpLocalMatA, 0, worldOut, headSlot * 12);
  }

  // Arms: 3 pairs, left then right. Preserve wings folded on back; attenuate secondary non-wing pairs.
  const armPairCount = Math.min(morph.armPairs, 3);
  for (let pair = 0; pair < 3; pair++) {
    const isWingPair = morph.hasWings && armPairCount > 0 && pair === armPairCount - 1;
    const skipPair = pair >= armPairCount || !morph.hasArms || isWingPair;
    const pairScale = pair === 0 ? 1 : 0.55;
    for (let side = 0; side < 2; side++) {
      const base = 23 + pair * 6 + side * 3;
      const upIdx = base + 2;
      const foIdx = base + 1;
      const haIdx = base;
      if (skipPair) {
        worldOut.set(tmpWorldChest, upIdx * 12);
        worldOut.set(tmpWorldChest, foIdx * 12);
        worldOut.set(tmpWorldChest, haIdx * 12);
        continue;
      }
      const srcBase = 23 + side * 3;
      dampDeltaRotation(deltas, (srcBase + 2) * 12, pairScale, tmpMorphArm, 0);
      writeLocalAboutPivot(tmpMorphArm, 0, pivots[upIdx * 3]!, pivots[upIdx * 3 + 1]!, pivots[upIdx * 3 + 2]!, tmpLocalMatA, 0);
      mul3x4(tmpWorldChest, 0, tmpLocalMatA, 0, worldOut, upIdx * 12);
      dampDeltaRotation(deltas, (srcBase + 1) * 12, pairScale, tmpMorphArm, 0);
      writeLocalAboutPivot(tmpMorphArm, 0, pivots[foIdx * 3]!, pivots[foIdx * 3 + 1]!, pivots[foIdx * 3 + 2]!, tmpLocalMatA, 0);
      mul3x4(worldOut, upIdx * 12, tmpLocalMatA, 0, worldOut, foIdx * 12);
      dampDeltaRotation(deltas, srcBase * 12, pairScale, tmpMorphArm, 0);
      writeLocalAboutPivot(tmpMorphArm, 0, pivots[haIdx * 3]!, pivots[haIdx * 3 + 1]!, pivots[haIdx * 3 + 2]!, tmpLocalMatA, 0);
      mul3x4(worldOut, foIdx * 12, tmpLocalMatA, 0, worldOut, haIdx * 12);
    }
  }

  // Legs: 3 pairs, left then right. Skip if legless; diagonal/tripod alternating sweep + clamp if shelled/multi-legged.
  const legPairCount = Math.min(morph.legPairs, 3);
  const multiOrShelled = morph.shelled || legPairCount >= 2;
  for (let pair = 0; pair < 3; pair++) {
    for (let side = 0; side < 2; side++) {
      const base = 41 + pair * 6 + side * 3;
      const thIdx = base + 2;
      const caIdx = base + 1;
      const ftIdx = base;
      if (pair >= legPairCount) {
        worldOut.set(tmpWorldRoot, thIdx * 12);
        worldOut.set(tmpWorldRoot, caIdx * 12);
        worldOut.set(tmpWorldRoot, ftIdx * 12);
        continue;
      }
      const srcBase = 41 + side * 3;
      if (multiOrShelled) {
        const altSign = ((pair + side) & 1) === 0 ? 1 : -1;
        const swing = Math.max(-0.40, Math.min(0.40, Math.atan2(deltas[43 * 12 + 9]!, deltas[43 * 12 + 10]!))) * 0.55 * altSign;
        if (morph.shelled) {
          writeRotZ3x4(swing, tmpMorphThigh, 0);
          writeIdentity3x4(tmpMorphCalf, 0);
          writeIdentity3x4(tmpMorphFoot, 0);
        } else {
          writeRotX3x4(swing, tmpMorphThigh, 0);
          dampDeltaRotation(deltas, (srcBase + 1) * 12, 0.25, tmpMorphCalf, 0);
          writeIdentity3x4(tmpMorphFoot, 0);
        }
        writeLocalAboutPivot(tmpMorphThigh, 0, pivots[thIdx * 3]!, pivots[thIdx * 3 + 1]!, pivots[thIdx * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(tmpWorldRoot, 0, tmpLocalMatA, 0, worldOut, thIdx * 12);
        writeLocalAboutPivot(tmpMorphCalf, 0, pivots[caIdx * 3]!, pivots[caIdx * 3 + 1]!, pivots[caIdx * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(worldOut, thIdx * 12, tmpLocalMatA, 0, worldOut, caIdx * 12);
        writeLocalAboutPivot(tmpMorphFoot, 0, pivots[ftIdx * 3]!, pivots[ftIdx * 3 + 1]!, pivots[ftIdx * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(worldOut, caIdx * 12, tmpLocalMatA, 0, worldOut, ftIdx * 12);
      } else {
        writeLocalAboutPivot(deltas, (srcBase + 2) * 12, pivots[thIdx * 3]!, pivots[thIdx * 3 + 1]!, pivots[thIdx * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(tmpWorldRoot, 0, tmpLocalMatA, 0, worldOut, thIdx * 12);
        writeLocalAboutPivot(deltas, (srcBase + 1) * 12, pivots[caIdx * 3]!, pivots[caIdx * 3 + 1]!, pivots[caIdx * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(worldOut, thIdx * 12, tmpLocalMatA, 0, worldOut, caIdx * 12);
        writeLocalAboutPivot(deltas, srcBase * 12, pivots[ftIdx * 3]!, pivots[ftIdx * 3 + 1]!, pivots[ftIdx * 3 + 2]!, tmpLocalMatA, 0);
        mul3x4(worldOut, caIdx * 12, tmpLocalMatA, 0, worldOut, ftIdx * 12);
      }
    }
  }

  // Jaws (59..60) follow primary head
  worldOut.set(worldOut.subarray(7 * 12, 8 * 12), 59 * 12);
  worldOut.set(worldOut.subarray(7 * 12, 8 * 12), 60 * 12);
}

function sampleNativePose(
  nativePoses: Float32Array,
  nativePoseFrames: number,
  poseSlot: number,
  phase: number,
  outBones: Float32Array,
): void {
  const frames = nativePoseFrames;
  const looping = poseSlot === 0 || poseSlot === 1;
  const p = Number.isFinite(phase) ? phase : 0;
  let f0 = 0;
  let f1 = 0;
  let t = 0;
  if (frames > 1) {
    if (looping) {
      const w = ((p % 1) + 1) % 1;
      const fp = w * frames;
      f0 = Math.floor(fp) % frames;
      f1 = (f0 + 1) % frames;
      t = fp - Math.floor(fp);
    } else {
      const fp = Math.max(0, Math.min(1, p)) * (frames - 1);
      f0 = Math.min(frames - 1, Math.floor(fp));
      f1 = Math.min(frames - 1, f0 + 1);
      t = fp - f0;
    }
  }
  const stride = PREVIEW_BONES * 12;
  const base0 = (poseSlot * frames + f0) * stride;
  const base1 = (poseSlot * frames + f1) * stride;
  for (let b = 0; b < PREVIEW_BONES; b++) {
    interpolate3x4(nativePoses, base0 + b * 12, nativePoses, base1 + b * 12, t, outBones, b * 12);
  }
}

interface SpeciesArchetypeEntry {
  readonly kind: 'species';
  readonly handle: number;
  readonly group: THREE.Group;
  readonly meshes: ReturnType<typeof skinMesh>[];
  readonly textures: THREE.Texture[];
  readonly restBones: Float32Array;
  readonly hipHeight: number;
  readonly jointPivots: Float32Array;
  readonly chestPivot: readonly [number, number, number];
  readonly torsoBack: number;
  readonly torsoWaist: number;
  readonly neckCount: number;
  readonly headCount: number;
  readonly morph: MorphologyState;
  readonly nativePoseFrames: number;
  readonly nativePoses: Float32Array | null;
  readonly headPivot: readonly [number, number, number];
  readonly footOfNeck: readonly [number, number, number];
  readonly handRestPivot: readonly [number, number, number];
  readonly hasNeck: boolean;
  readonly vramBytes: number;
  readonly accentPrimary: number;
  readonly accentSecondary: number;
  rows: Float32Array;
  readonly dataTex: { value: THREE.DataTexture | null };
  count: number;
}

interface RigArchetypeEntry {
  readonly kind: 'rig';
  readonly handle: number;
  readonly group: THREE.Group;
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial>;
  readonly texture: THREE.Texture | null;
  readonly rig: OsmmV2MeshData;
  readonly vramBytes: number;
  rows: Float32Array;
  readonly dataTex: { value: THREE.DataTexture | null };
  count: number;
}

type ArchetypeEntry = SpeciesArchetypeEntry | RigArchetypeEntry;

export interface ModActorsDeps {
  readonly scene: Pick<ShipScene, 'addToRun'>;
  figureArchetype?(
    speciesKey: string | null,
    body: PreviewBody,
    outfitKind: PreviewOutfitKind,
    outfitTexFile?: string | null,
    maskFile?: string | null,
  ): Promise<FigureArchetypeAnswer>;
  propAsset?(modId: string, meshHandle: number): { readonly geometry: THREE.BufferGeometry; readonly material: THREE.Material } | null;
}

export class ModActors {
  readonly maxVramBytes = MAX_ARCHETYPE_VRAM_BYTES;
  private readonly entries = new Map<number, ArchetypeEntry>();
  private readonly clips = new Map<number, OsmaClipData>();
  private readonly clipSemantics = new Map<number, string>();
  private readonly batchesByMod = new Map<string, ModActorBatchCmd[]>();
  private readonly actorPositions = new Map<number, readonly [number, number, number]>();
  private readonly propsGroup = new THREE.Group();
  private readonly propPool: THREE.Mesh[] = [];
  private activePropCount = 0;
  private readonly tmpHandMat = new THREE.Matrix4();
  private readonly tmpActorMat = new THREE.Matrix4();
  private readonly tmpSpeciesBonesA = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpSpeciesBonesB = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpSpeciesDeltas = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpSpeciesWorld = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpSpeciesNativeA = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpSpeciesNativeB = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpSpeciesOut = new Float32Array(PREVIEW_BONES * 12);
  private readonly tmpRigLocal = new Float32Array(MAX_OSMM_JOINTS * 12);
  private readonly tmpRigWorld = new Float32Array(MAX_OSMM_JOINTS * 12);
  private readonly tmpRigSkin = new Float32Array(MAX_OSMM_JOINTS * 12);
  private vramUsed = 0;
  private disposed = false;

  constructor(private readonly d: ModActorsDeps) {
    this.propsGroup.name = 'mod actor props';
  }

  get vramUsedBytes(): number {
    return this.vramUsed;
  }

  get archetypeCount(): number {
    return this.entries.size;
  }

  get clipCount(): number {
    return this.clips.size;
  }

  /** Latest ship-local positions of submitted actors for 3D speech bubbles & dialogue range checks. */
  getActorPositions(): ReadonlyMap<number, readonly [number, number, number]> {
    return this.actorPositions;
  }

  /** Test & debug accessor for the last uploaded instance texture buffer of `handle`. */
  getInstanceRowSnapshot(handle: number): Float32Array | null {
    const entry = this.entries.get(handle);
    if (!entry || entry.count === 0) return null;
    const rowLen = (entry.kind === 'species' ? ACTOR_ROW : RIG_ROW) * 4;
    return entry.rows.slice(0, entry.count * rowLen);
  }

  /** Test & debug accessor for the active prop mesh matrix at `index`. */
  getActivePropMatrix(index = 0): THREE.Matrix4 | null {
    return index >= 0 && index < this.activePropCount ? this.propPool[index]!.matrix.clone() : null;
  }

  /** Registers and validates a binary `.osma` v1 animation clip. Returns 1 on success, 0 if invalid. */
  registerClip(handle: number, bytes: Uint8Array, clipName?: string): number {
    if (this.disposed) return 0;
    try {
      const parsed = parseOsma(bytes);
      const id = handle >>> 0;
      this.clips.set(id, parsed);
      const sem = normalizeClipSemanticName(clipName);
      if (sem) this.clipSemantics.set(id, sem);
      else this.clipSemantics.delete(id);
      return 1;
    } catch {
      return 0;
    }
  }

  freeClip(handle: number): void {
    const id = handle >>> 0;
    this.clips.delete(id);
    this.clipSemantics.delete(id);
  }

  /** Registers a species/outfit archetype through doc-server's disk-backed `figure.archetype` op. */
  async registerSpeciesArchetype(
    handle: number,
    speciesKey: string | null,
    outfitKind: PreviewOutfitKind,
    body: PreviewBody,
    opts: {
      readonly outfitTexFile?: string | null;
      readonly maskFile?: string | null;
      readonly extraPictures?: Readonly<Record<string, api.GamePicture>>;
      readonly accentPrimary?: number;
      readonly accentSecondary?: number;
    } = {},
  ): Promise<number> {
    if (this.disposed || !this.d.figureArchetype) return 0;
    const ans = await this.d.figureArchetype(speciesKey, body, outfitKind, opts.outfitTexFile, opts.maskFile);
    if (this.disposed || !ans.ok) return 0;

    const pictures = opts.extraPictures ? { ...ans.pictures, ...opts.extraPictures } : ans.pictures;
    const existingBytes = this.entries.get(handle)?.vramBytes ?? 0;
    const geomBytes = ans.archetype.skins.reduce(
      (sum, s) => sum + s.pos.byteLength + s.normal.byteLength + s.uv.byteLength + s.faces.byteLength + s.bone.byteLength + s.weight.byteLength,
      0,
    );
    const bytes = estimateArchetypeVramBytes(pictures, geomBytes);
    if (this.vramUsed - existingBytes + bytes > this.maxVramBytes) {
      return 0;
    }

    this.freeArchetype(handle);
    const entry = this.buildSpeciesEntry(handle, ans.archetype, pictures, bytes, opts);
    this.entries.set(handle, entry);
    this.vramUsed += bytes;
    this.d.scene.addToRun(entry.group);
    return 1;
  }

  /** Registers a skeletal `.osmm` v2 custom rig archetype with GPU skinning. */
  registerRigArchetype(
    handle: number,
    osmmBytes: Uint8Array,
    texture?: api.GamePicture | null,
  ): number {
    if (this.disposed) return 0;
    let rig: OsmmV2MeshData;
    try {
      rig = parseOsmmV2(osmmBytes);
    } catch {
      return 0;
    }
    const existingBytes = this.entries.get(handle)?.vramBytes ?? 0;
    const texBytes = texture ? texture.w * texture.h * 4 : 0;
    const bytes = rig.positions.byteLength + rig.normals.byteLength + rig.uvs.byteLength + rig.indices.byteLength + rig.boneIdx.byteLength + rig.boneWt.byteLength + texBytes;
    if (this.vramUsed - existingBytes + bytes > this.maxVramBytes) return 0;

    this.freeArchetype(handle);
    const geo = new THREE.InstancedBufferGeometry();
    geo.setAttribute('position', new THREE.BufferAttribute(rig.positions, 3));
    geo.setAttribute('normal', new THREE.BufferAttribute(rig.normals, 3));
    geo.setAttribute('uv', new THREE.BufferAttribute(rig.uvs, 2));
    const bIdx = new Float32Array(rig.boneIdx.length);
    const bWt = new Float32Array(rig.boneWt.length);
    for (let i = 0; i < rig.boneIdx.length; i++) bIdx[i] = rig.boneIdx[i]!;
    for (let i = 0; i < rig.boneWt.length; i++) bWt[i] = rig.boneWt[i]! / 255;
    geo.setAttribute('boneIndex', new THREE.BufferAttribute(bIdx, 4));
    geo.setAttribute('boneWeight', new THREE.BufferAttribute(bWt, 4));
    geo.setIndex(new THREE.BufferAttribute(rig.indices, 1));
    geo.instanceCount = 0;

    const tex = texture ? pixelTexture(texture, false) : null;
    const fallbackTex = tex ?? pixelTexture({ w: 1, h: 1, px: Uint8Array.of(200, 200, 200, 255) }, false);
    const dataTex = { value: null as THREE.DataTexture | null };
    const { alSunAt, alSunColour } = aboardUniforms();
    const mat = new THREE.ShaderMaterial({
      vertexShader: RIG_VERTEX,
      fragmentShader: RIG_FRAGMENT,
      uniforms: { alSunAt, alSunColour, rigData: dataTex, rigMap: { value: fallbackTex } },
      side: THREE.FrontSide,
      depthWrite: true,
      toneMapped: false,
    });
    const mesh = new THREE.Mesh(geo, mat);
    mesh.frustumCulled = false;
    mesh.raycast = () => undefined;
    const group = new THREE.Group();
    group.name = `mod actor rig ${handle}`;
    group.visible = false;
    group.add(mesh);
    this.d.scene.addToRun(group);

    this.entries.set(handle, {
      kind: 'rig',
      handle,
      group,
      mesh,
      texture: fallbackTex,
      rig,
      vramBytes: bytes,
      rows: new Float32Array(0),
      dataTex,
      count: 0,
    });
    this.vramUsed += bytes;
    return 1;
  }

  freeArchetype(handle: number): void {
    const entry = this.entries.get(handle);
    if (!entry) return;
    this.entries.delete(handle);
    this.vramUsed = Math.max(0, this.vramUsed - entry.vramBytes);
    entry.group.removeFromParent();
    entry.dataTex.value?.dispose();
    if (entry.kind === 'species') {
      for (const m of entry.meshes) {
        m.geometry.dispose();
        m.material.dispose();
      }
      for (const t of entry.textures) t.dispose();
    } else {
      entry.mesh.geometry.dispose();
      entry.mesh.material.dispose();
      entry.texture?.dispose();
    }
  }

  applyBatches(modId: string, batches: readonly ModActorBatchCmd[]): void {
    if (this.disposed) return;
    this.batchesByMod.set(modId, [...batches]);
  }

  stopMod(modId: string): void {
    this.batchesByMod.delete(modId);
  }

  /** Evaluates `.osma` animations, uploads per-instance bone/place/light/accent rows, and updates pooled dominant-hand prop meshes. */
  draw(): void {
    if (this.disposed) return;
    for (const entry of this.entries.values()) entry.count = 0;
    this.actorPositions.clear();
    this.activePropCount = 0;

    for (const [modId, batches] of this.batchesByMod) {
      for (const batch of batches) {
        if (batch.frameKind !== OSM_FRAME_SHIP) continue;
        for (const inst of batch.instances) {
          this.actorPositions.set(inst.actorId, [inst.xform[3] ?? 0, inst.xform[7] ?? 0, inst.xform[11] ?? 0]);
          const entry = this.entries.get(inst.archetype);
          if (!entry) continue;
          if (entry.kind === 'species') {
            const bones = this.evaluateSpeciesBones(entry, inst);
            this.pushSpeciesInstance(entry, inst, bones);
            if (inst.propMesh > 0 && entry.morph.hasArms && this.d.propAsset) {
              this.attachProp(modId, entry, inst, bones, DOMINANT_HAND_BONE);
            }
          } else {
            this.evaluateRigBones(entry.rig, inst);
            this.pushRigInstance(entry, inst, this.tmpRigSkin);
          }
        }
      }
    }

    for (let i = this.activePropCount; i < this.propPool.length; i++) {
      this.propPool[i]!.visible = false;
    }
    if (this.activePropCount > 0 && !this.propsGroup.parent) this.d.scene.addToRun(this.propsGroup);
    else if (this.activePropCount === 0 && this.propsGroup.parent) this.propsGroup.removeFromParent();

    for (const entry of this.entries.values()) {
      entry.group.visible = entry.count > 0;
      if (entry.kind === 'species') {
        for (const m of entry.meshes) m.geometry.instanceCount = entry.count;
      } else {
        entry.mesh.geometry.instanceCount = entry.count;
      }
      if (entry.count > 0 && entry.dataTex.value) entry.dataTex.value.needsUpdate = true;
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.batchesByMod.clear();
    this.actorPositions.clear();
    this.clips.clear();
    this.clipSemantics.clear();
    for (const pm of this.propPool) pm.removeFromParent();
    this.propPool.length = 0;
    this.activePropCount = 0;
    this.propsGroup.removeFromParent();
    for (const handle of [...this.entries.keys()]) this.freeArchetype(handle);
  }

  private evaluateSpeciesBones(entry: SpeciesArchetypeEntry, inst: ModActorInstance): Float32Array {
    const { restBones } = entry;
    const clipA = inst.clipA > 0 ? this.clips.get(inst.clipA) : undefined;
    const clipB = inst.clipB > 0 ? this.clips.get(inst.clipB) : undefined;
    const hasA = clipA !== undefined && clipA.jointMode === 0;
    const hasB = clipB !== undefined && clipB.jointMode === 0;
    const w = Number.isFinite(inst.blend) ? Math.max(0, Math.min(1, inst.blend)) : 0;

    const nativeAvailable =
      !entry.morph.isUprightBiped &&
      entry.nativePoses !== null &&
      entry.nativePoseFrames > 0 &&
      entry.nativePoses.length >= NATIVE_POSE_COUNT * entry.nativePoseFrames * PREVIEW_BONES * 12;

    const semA = inst.clipA > 0 ? (this.clipSemantics.get(inst.clipA >>> 0) ?? '') : '';
    const semB = inst.clipB > 0 ? (this.clipSemantics.get(inst.clipB >>> 0) ?? '') : '';
    const nativeSlotA = nativeAvailable ? (NATIVE_POSE_SLOT[semA] ?? -1) : -1;
    const nativeSlotB = nativeAvailable ? (NATIVE_POSE_SLOT[semB] ?? -1) : -1;

    if (!hasA && !hasB) {
      this.tmpSpeciesOut.set(restBones);
    } else if (nativeSlotA >= 0 || (w > 0 && nativeSlotB >= 0)) {
      const evalFk = (clip: OsmaClipData | undefined, phase: number, dst: Float32Array): void => {
        if (!clip) {
          dst.set(restBones);
          return;
        }
        for (let b = 0; b < PREVIEW_BONES; b++) writeIdentity3x4(this.tmpSpeciesDeltas, b * 12);
        const [f0, f1, t] = frameBlend(clip, phase);
        for (let j = 0; j < clip.jointCount; j++) {
          sampleClipJoint(clip, f0, f1, t, j, this.tmpSpeciesDeltas, clip.jointIndices[j]! * 12);
        }
        composeCanonicalFkDeltas(
          this.tmpSpeciesDeltas,
          entry.jointPivots,
          entry.hipHeight,
          entry.torsoBack,
          entry.torsoWaist,
          entry.neckCount,
          entry.headCount,
          entry.chestPivot,
          entry.morph,
          this.tmpSpeciesWorld,
        );
        for (let b = 0; b < PREVIEW_BONES; b++) {
          mul3x4(this.tmpSpeciesWorld, b * 12, restBones, b * 12, dst, b * 12);
        }
      };

      if (nativeSlotA >= 0) {
        sampleNativePose(entry.nativePoses!, entry.nativePoseFrames, nativeSlotA, inst.phaseA, this.tmpSpeciesNativeA);
      } else {
        evalFk(hasA ? clipA : undefined, inst.phaseA, this.tmpSpeciesNativeA);
      }

      if (hasB && w > 0) {
        if (nativeSlotB >= 0) {
          sampleNativePose(entry.nativePoses!, entry.nativePoseFrames, nativeSlotB, inst.phaseB, this.tmpSpeciesNativeB);
        } else {
          evalFk(clipB, inst.phaseB, this.tmpSpeciesNativeB);
        }
        for (let b = 0; b < PREVIEW_BONES; b++) {
          interpolate3x4(this.tmpSpeciesNativeA, b * 12, this.tmpSpeciesNativeB, b * 12, w, this.tmpSpeciesOut, b * 12);
        }
      } else {
        this.tmpSpeciesOut.set(this.tmpSpeciesNativeA);
      }
    } else {
      // Sample clips as joint-local deltas (Identity for unanimated slots).
      for (let b = 0; b < PREVIEW_BONES; b++) writeIdentity3x4(this.tmpSpeciesBonesA, b * 12);
      if (hasA) {
        const [f0, f1, t] = frameBlend(clipA, inst.phaseA);
        for (let j = 0; j < clipA.jointCount; j++) {
          sampleClipJoint(clipA, f0, f1, t, j, this.tmpSpeciesBonesA, clipA.jointIndices[j]! * 12);
        }
      }
      if (hasB && w > 0) {
        for (let b = 0; b < PREVIEW_BONES; b++) writeIdentity3x4(this.tmpSpeciesBonesB, b * 12);
        const [g0, g1, gt] = frameBlend(clipB, inst.phaseB);
        for (let j = 0; j < clipB.jointCount; j++) {
          sampleClipJoint(clipB, g0, g1, gt, j, this.tmpSpeciesBonesB, clipB.jointIndices[j]! * 12);
        }
        for (let b = 0; b < PREVIEW_BONES; b++) {
          interpolate3x4(this.tmpSpeciesBonesA, b * 12, this.tmpSpeciesBonesB, b * 12, w, this.tmpSpeciesDeltas, b * 12);
        }
      } else {
        this.tmpSpeciesDeltas.set(this.tmpSpeciesBonesA);
      }

      // Compose local deltas hierarchically around standing-pose joint pivots, then apply to standing restBones.
      composeCanonicalFkDeltas(
        this.tmpSpeciesDeltas,
        entry.jointPivots,
        entry.hipHeight,
        entry.torsoBack,
        entry.torsoWaist,
        entry.neckCount,
        entry.headCount,
        entry.chestPivot,
        entry.morph,
        this.tmpSpeciesWorld,
      );
      for (let b = 0; b < PREVIEW_BONES; b++) {
        mul3x4(this.tmpSpeciesWorld, b * 12, restBones, b * 12, this.tmpSpeciesOut, b * 12);
      }
    }

    // `seated` stays false until `OsmActorInstance.flags` defines a seated bit.
    applyHeadAim(
      this.tmpSpeciesOut,
      inst.headYaw,
      inst.headPitch,
      false,
      entry.headPivot,
      entry.hasNeck ? entry.footOfNeck : null,
    );
    return this.tmpSpeciesOut;
  }

  private evaluateRigBones(rig: OsmmV2MeshData, inst: ModActorInstance): void {
    const clipA = inst.clipA > 0 ? this.clips.get(inst.clipA) : undefined;
    const clipB = inst.clipB > 0 ? this.clips.get(inst.clipB) : undefined;
    const hasA = clipA !== undefined && clipA.jointMode === 1;
    const hasB = clipB !== undefined && clipB.jointMode === 1;
    const [fa0, fa1, ta] = hasA ? frameBlend(clipA, inst.phaseA) : [0, 0, 0];
    const [fb0, fb1, tb] = hasB ? frameBlend(clipB, inst.phaseB) : [0, 0, 0];
    const w = Number.isFinite(inst.blend) ? Math.max(0, Math.min(1, inst.blend)) : 0;

    for (let j = 0; j < rig.jointCount; j++) {
      const jt = rig.joints[j]!;
      const lo = j * 12;
      const ia = hasA ? clipA.jointNames.indexOf(jt.name) : -1;
      const ib = hasB ? clipB.jointNames.indexOf(jt.name) : -1;
      if (ia >= 0) sampleClipJoint(clipA!, fa0, fa1, ta, ia, this.tmpRigLocal, lo);
      else trsTo3x4(jt, this.tmpRigLocal, lo);

      if (hasB && w > 0 && (ia >= 0 || ib >= 0)) {
        if (ib >= 0) sampleClipJoint(clipB!, fb0, fb1, tb, ib, tmpBoneScratch, 0);
        else trsTo3x4(jt, tmpBoneScratch, 0);
        interpolate3x4(this.tmpRigLocal, lo, tmpBoneScratch, 0, w, this.tmpRigLocal, lo);
      }

      if (jt.parentIndex >= 0 && jt.parentIndex < j) {
        mul3x4(this.tmpRigWorld, jt.parentIndex * 12, this.tmpRigLocal, lo, this.tmpRigWorld, lo);
      } else {
        for (let k = 0; k < 12; k++) this.tmpRigWorld[lo + k] = this.tmpRigLocal[lo + k]!;
      }
      mul3x4(this.tmpRigWorld, lo, jt.invBind, 0, this.tmpRigSkin, lo);
    }
    for (let j = rig.jointCount; j < MAX_OSMM_JOINTS; j++) {
      writeIdentity3x4(this.tmpRigSkin, j * 12);
    }
  }

  private buildSpeciesEntry(
    handle: number,
    arch: FigureArchetypeOut,
    pictures: Readonly<Record<string, api.GamePicture>>,
    vramBytes: number,
    opts: { readonly outfitTexFile?: string | null; readonly maskFile?: string | null; readonly accentPrimary?: number; readonly accentSecondary?: number },
  ): SpeciesArchetypeEntry {
    const spec = resolveOutfitRenderSpec(arch.outfitKind, arch.skinType, opts.outfitTexFile, opts.maskFile ?? arch.mask);
    const textures: THREE.Texture[] = [];
    const kept = new Map<string, THREE.Texture>();
    const none = pixelTexture({ w: 1, h: 1, px: Uint8Array.of(158, 158, 158, 255) }, false);
    textures.push(none);
    const getTex = (file: string | null): THREE.Texture => {
      if (!file) return none;
      let t = kept.get(file);
      if (!t) {
        const pic = pictures[file];
        if (!pic) return none;
        t = pixelTexture(pic, false);
        kept.set(file, t);
        textures.push(t);
      }
      return t;
    };
    const maskTex = spec.useAccentMask && pictures[spec.maskFile] ? getTex(spec.maskFile) : null;
    const dataTex = { value: null as THREE.DataTexture | null };
    const meshes = arch.skins.map((skin) => {
      const wear = skin.clothesOffsetWear[2] ?? 0;
      const isClothed = wear > 0;
      const isPaHelmet = skin.materialTag === 'pa_helmet';
      const overrideFile = isPaHelmet ? spec.helmetClothesFile : spec.bodyClothesFile;
      const applyOverride = isClothed && !isPaHelmet && (Boolean(opts.outfitTexFile) || skin.clothes === overrideFile);
      const adjusted = applyOverride
        ? {
            ...skin,
            clothes: overrideFile,
            clothesOffsetWear: Float32Array.of(spec.clothesOffsetX, 0, wear),
          }
        : isPaHelmet
          ? { ...skin, clothes: spec.helmetClothesFile }
          : skin;
      return skinMesh(adjusted, dataTex, getTex, isClothed && !isPaHelmet ? maskTex : null);
    });
    const group = new THREE.Group();
    group.name = `mod actor species ${handle}`;
    group.visible = false;
    if (meshes.length > 0) group.add(...meshes);

    const restBones = arch.restBones.length >= PREVIEW_BONES * 12 ? arch.restBones : new Float32Array(PREVIEW_BONES * 12);
    const hipHeight = typeof arch.hipHeight === 'number' && Number.isFinite(arch.hipHeight) ? arch.hipHeight : 0;
    const jointPivots = arch.jointPivots && arch.jointPivots.length >= PREVIEW_BONES * 3
      ? arch.jointPivots
      : new Float32Array(PREVIEW_BONES * 3);
    const footOfNeck: readonly [number, number, number] =
      arch.footOfNeck.length >= 3 ? [arch.footOfNeck[0]!, arch.footOfNeck[1]!, arch.footOfNeck[2]!] : [0, 0, 0];
    const torsoBack = arch.torsoBack ?? 2;
    const torsoWaist = arch.torsoWaist ?? 2;
    const neckCount = arch.neckCount ?? (arch.hasNeck ? 1 : 0);
    const headCount = arch.headCount ?? 1;
    let chestPivot: readonly [number, number, number] = [0, 0, hipHeight];
    if (hipHeight !== 0 && torsoBack > 0) {
      if (arch.hasNeck) {
        const neckWorld = transformBonePoint(restBones, 8, footOfNeck);
        chestPivot = [neckWorld[0] * 0.5, neckWorld[1] * 0.5, (hipHeight + neckWorld[2]) * 0.5];
      } else {
        const hx = jointPivots[7 * 3]!;
        const hy = jointPivots[7 * 3 + 1]!;
        const hz = jointPivots[7 * 3 + 2]!;
        chestPivot = hz > hipHeight
          ? [hx * 0.5, hy * 0.5, (hipHeight + hz) * 0.5]
          : [0, 0, hipHeight * 1.3];
      }
    }

    const morph: MorphologyState = {
      legPairs: arch.legPairs ?? 1,
      armPairs: arch.armPairs ?? 1,
      hasWings: arch.hasWings ?? false,
      hasArms: arch.hasArms ?? true,
      tailCount: arch.tailCount ?? 0,
      shelled: arch.shelled ?? false,
      torsoThick: arch.torsoThick ?? 0.8,
      backUpRad: arch.backUpRad ?? 1.4835,
      isUprightBiped: arch.isUprightBiped ?? true,
    };

    // Compute rest-pose dominant-hand palm pivot (`restBones[hand]^-1 * jointPivots[hand] + palm offset`)
    // so skinning matrix `bones[hand] * Translate(handRestPivot)` places prop origin (0,0,0) in the posed hand.
    const handBo = DOMINANT_HAND_BONE * 12;
    const handRestMat = new THREE.Matrix4().set(
      restBones[handBo] ?? 1, restBones[handBo + 1] ?? 0, restBones[handBo + 2] ?? 0, restBones[handBo + 3] ?? 0,
      restBones[handBo + 4] ?? 0, restBones[handBo + 5] ?? 1, restBones[handBo + 6] ?? 0, restBones[handBo + 7] ?? 0,
      restBones[handBo + 8] ?? 0, restBones[handBo + 9] ?? 0, restBones[handBo + 10] ?? 1, restBones[handBo + 11] ?? 0,
      0, 0, 0, 1,
    );
    let handRestPivot: readonly [number, number, number] = [0, 0, 0];
    if (Math.abs(handRestMat.determinant()) > 1e-6) {
      const invHand = handRestMat.clone().invert();
      const wristStand = new THREE.Vector3(
        jointPivots[DOMINANT_HAND_BONE * 3] ?? 0,
        jointPivots[DOMINANT_HAND_BONE * 3 + 1] ?? 0,
        jointPivots[DOMINANT_HAND_BONE * 3 + 2] ?? 0,
      );
      const wristRest = wristStand.applyMatrix4(invHand);
      if (Number.isFinite(wristRest.x) && Number.isFinite(wristRest.y) && Number.isFinite(wristRest.z)) {
        // Rest-pose arms extend along +y from shoulder -> elbow -> wrist -> fingers.
        handRestPivot = [wristRest.x, wristRest.y + 0.25, wristRest.z];
      }
    }

    return {
      kind: 'species',
      handle,
      group,
      meshes,
      textures,
      restBones,
      hipHeight,
      jointPivots,
      chestPivot,
      torsoBack,
      torsoWaist,
      neckCount,
      headCount,
      morph,
      nativePoseFrames: arch.nativePoseFrames ?? 0,
      nativePoses: arch.nativePoses ?? null,
      headPivot: arch.headPivot.length >= 3 ? [arch.headPivot[0]!, arch.headPivot[1]!, arch.headPivot[2]!] : [0, 0, 0],
      footOfNeck,
      handRestPivot,
      hasNeck: arch.hasNeck,
      vramBytes,
      accentPrimary: opts.accentPrimary ?? 0xffffffff,
      accentSecondary: opts.accentSecondary ?? 0xffffffff,
      rows: new Float32Array(0),
      dataTex,
      count: 0,
    };
  }

  private pushSpeciesInstance(entry: SpeciesArchetypeEntry, inst: ModActorInstance, bones: Float32Array): void {
    const rowLen = ACTOR_ROW * 4;
    if ((entry.count + 1) * rowLen > entry.rows.length) {
      const more = new Float32Array(Math.max(4, entry.count * 2) * rowLen);
      more.set(entry.rows);
      entry.rows = more;
      entry.dataTex.value?.dispose();
      entry.dataTex.value = new THREE.DataTexture(more, ACTOR_ROW, more.length / rowLen, THREE.RGBAFormat, THREE.FloatType);
    }
    const lt: readonly [number, number, number, number] = [
      inst.light[0] >= 0 ? inst.light[0] : 0.75,
      inst.light[1] >= 0 ? inst.light[1] : 0.75,
      inst.light[2] >= 0 ? inst.light[2] : 0.75,
      inst.light[3] >= 0 ? inst.light[3] : 0.5,
    ];
    const acc1 = entry.accentPrimary || inst.tintRgba || 0;
    layActorRow(entry.rows, ACTOR_ROW, entry.count++, bones, inst.xform, lt, acc1, entry.accentSecondary);
  }

  private pushRigInstance(entry: RigArchetypeEntry, inst: ModActorInstance, skinBones: Float32Array): void {
    const rowLen = RIG_ROW * 4;
    if ((entry.count + 1) * rowLen > entry.rows.length) {
      const more = new Float32Array(Math.max(4, entry.count * 2) * rowLen);
      more.set(entry.rows);
      entry.rows = more;
      entry.dataTex.value?.dispose();
      entry.dataTex.value = new THREE.DataTexture(more, RIG_ROW, more.length / rowLen, THREE.RGBAFormat, THREE.FloatType);
    }
    const start = entry.count++ * rowLen;
    entry.rows.set(skinBones.subarray(0, MAX_OSMM_JOINTS * 12), start);
    const p = start + MAX_OSMM_JOINTS * 3 * 4;
    for (let k = 0; k < 12; k++) entry.rows[p + k] = inst.xform[k] ?? (k % 5 === 0 ? 1 : 0);
    const l = p + 12;
    entry.rows[l] = inst.light[0] >= 0 ? inst.light[0] : 0.75;
    entry.rows[l + 1] = inst.light[1] >= 0 ? inst.light[1] : 0.75;
    entry.rows[l + 2] = inst.light[2] >= 0 ? inst.light[2] : 0.75;
    entry.rows[l + 3] = inst.light[3] >= 0 ? inst.light[3] : 0.5;
  }

  private attachProp(
    modId: string,
    entry: SpeciesArchetypeEntry,
    inst: ModActorInstance,
    bones: Float32Array,
    boneIndex: number,
  ): void {
    const asset = this.d.propAsset?.(modId, inst.propMesh);
    if (!asset) return;
    let mesh = this.propPool[this.activePropCount];
    if (!mesh) {
      mesh = new THREE.Mesh(asset.geometry, asset.material);
      mesh.matrixAutoUpdate = false;
      mesh.raycast = () => undefined;
      this.propsGroup.add(mesh);
      this.propPool.push(mesh);
    } else {
      if (mesh.geometry !== asset.geometry) mesh.geometry = asset.geometry;
      if (mesh.material !== asset.material) mesh.material = asset.material;
    }
    this.activePropCount++;
    const bo = boneIndex * 12;
    const b0 = bones[bo] ?? 1;
    const b1 = bones[bo + 1] ?? 0;
    const b2 = bones[bo + 2] ?? 0;
    const b3 = bones[bo + 3] ?? 0;
    const b4 = bones[bo + 4] ?? 0;
    const b5 = bones[bo + 5] ?? 1;
    const b6 = bones[bo + 6] ?? 0;
    const b7 = bones[bo + 7] ?? 0;
    const b8 = bones[bo + 8] ?? 0;
    const b9 = bones[bo + 9] ?? 0;
    const b10 = bones[bo + 10] ?? 1;
    const b11 = bones[bo + 11] ?? 0;
    const [px, py, pz] = entry.handRestPivot;
    // Transform rest-pose palm pivot through the skinning matrix so prop origin (0,0,0) sits in the posed hand.
    const tx = b0 * px + b1 * py + b2 * pz + b3;
    const ty = b4 * px + b5 * py + b6 * pz + b7;
    const tz = b8 * px + b9 * py + b10 * pz + b11;
    this.tmpHandMat.set(
      b0, b1, b2, tx,
      b4, b5, b6, ty,
      b8, b9, b10, tz,
      0, 0, 0, 1,
    );
    this.tmpActorMat.set(
      inst.xform[0] ?? 1, inst.xform[1] ?? 0, inst.xform[2] ?? 0, inst.xform[3] ?? 0,
      inst.xform[4] ?? 0, inst.xform[5] ?? 1, inst.xform[6] ?? 0, inst.xform[7] ?? 0,
      inst.xform[8] ?? 0, inst.xform[9] ?? 0, inst.xform[10] ?? 1, inst.xform[11] ?? 0,
      0, 0, 0, 1,
    );
    mesh.matrix.copy(this.tmpActorMat).multiply(this.tmpHandMat);
    mesh.matrixWorldNeedsUpdate = true;
    mesh.visible = true;
  }
}
