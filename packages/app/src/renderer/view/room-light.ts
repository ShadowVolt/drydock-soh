// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The light in the ship as it runs (Preview), for the face material: each part by the light of the room it is in, one sun, and the
// light of the suit they wear. It is worked out at each pixel, as the client does unless told otherwise (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:296).
// The editor's light (designer-light.ts) knows nothing of it. No DOM.
//
// **A part's room comes in as a vertex attribute with one value for the whole mesh** (an instanced one: a mesh drawn once has its first
// element at every corner). Parts of one room share one such attribute, so that a room's switch writes 16 bytes and a door between two
// rooms swaps an object; the faces' materials stay as many as there are looks, however many rooms there are.
import * as THREE from 'three';

/** The room's ambient light, and bit flags in w: bit 0 (1) when no sun comes in, bit 1 (2) for interior rooms. */
export const ROOM_LIGHT_ATTRIBUTE = 'roomLight';
/** What is added over the lit color: a window's glow by the light of its room (Sc.f.glsl's glowDiscard). */
export const ROOM_GLOW_ATTRIBUTE = 'roomGlow';
/** Where the ambient light comes from, a direction in the ship. Only the look "As in game" reads it (ship-light.ts); the ship's up but for the game's own models. */
export const ROOM_UP_ATTRIBUTE = 'roomUp';

/**
 * One light that parts share. A geometry let go must give it back first (takeLight(g, null)): three frees every buffer a disposed
 * geometry holds, and the others would go on drawing from the freed one.
 */
export class RoomLight {
  readonly light = new THREE.InstancedBufferAttribute(new Float32Array(4), 4);
  readonly glow = new THREE.InstancedBufferAttribute(new Float32Array(3), 3);
  readonly up = new THREE.InstancedBufferAttribute(Float32Array.of(0, 0, 1), 3);

  set(ambient: readonly [number, number, number], sunsBlocked: boolean, glow: readonly [number, number, number] = [0, 0, 0], interior = true): void {
    write(this.light, [...ambient, (sunsBlocked ? 1 : 0) + (interior ? 2 : 0)]);
    write(this.glow, glow);
  }

  /** The same for the look "As in game": `suns`, whether the designer's suns reach it, and `lamp`, whether the ship's own light does. */
  setOnShip(l: { readonly ambient: readonly [number, number, number]; readonly suns: boolean; readonly lamp: boolean; readonly glow?: readonly [number, number, number]; readonly up?: readonly [number, number, number] }): void {
    write(this.light, [...l.ambient, (l.suns ? 1 : 0) + (l.lamp ? 2 : 0)]);
    write(this.glow, l.glow ?? [0, 0, 0]);
    write(this.up, l.up ?? [0, 0, 1]);
  }
}

function write(at: THREE.InstancedBufferAttribute, v: readonly number[]): void {
  const a = at.array as Float32Array;
  if (v.every((x, i) => a[i] === Math.fround(x))) return;
  a.set(v);
  at.needsUpdate = true;
}

/** Lights geometry `g` by `r`, or by nothing any more. */
export function takeLight(g: THREE.BufferGeometry, r: RoomLight | null): void {
  if (r) {
    if (g.getAttribute(ROOM_LIGHT_ATTRIBUTE) === r.light) return;
    g.setAttribute(ROOM_LIGHT_ATTRIBUTE, r.light);
    g.setAttribute(ROOM_GLOW_ATTRIBUTE, r.glow);
    g.setAttribute(ROOM_UP_ATTRIBUTE, r.up);
  } else {
    g.deleteAttribute(ROOM_LIGHT_ATTRIBUTE);
    g.deleteAttribute(ROOM_GLOW_ATTRIBUTE);
    g.deleteAttribute(ROOM_UP_ATTRIBUTE);
  }
}

/** So many lights of shots and bursts shine at once: the game's default of 8 for all lights (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:386), less the suit's and the ship's own. */
export const MOST_BLASTS = 6;
/** So many dynamic mod lights shine per ship at once (API 1.1). */
export const MOST_MOD_LIGHTS = 16;
/** The light of a shot or a burst: where, in the ship's frame, its color, and its fall 1 / (kL d + kQ d²). */
export interface Blast {
  readonly at: THREE.Vector3;
  readonly colour: readonly [number, number, number];
  readonly kl: number;
  readonly kq: number;
}
/** A dynamic mod light in the ship's frame (API 1.1): exact H_SunLight.glsl attenuation and spot cone. */
export interface ModLightInput {
  readonly at: THREE.Vector3;
  readonly dir: THREE.Vector3;
  readonly rgb: readonly [number, number, number];
  readonly rangeFt: number;
  readonly cosInner: number;
  readonly cosOuter: number;
  readonly aboardOnly?: boolean;
}

/** Shared attenuation coefficients matching the native hook and H_SunLight.glsl: 1 / (kL * d + kQ * d²). */
export function modLightFalloff(rangeFt: number): { readonly kL: number; readonly kQ: number } {
  const r = Math.max(Number.isFinite(rangeFt) ? rangeFt : 1, 1);
  return { kL: 2.0 / r, kQ: 12.0 / (r * r) };
}

const clampRgb = (v: number, hi: number): number => (Number.isFinite(v) ? Math.max(0, Math.min(hi, v)) : 0);

/** The uniforms ABOARD_LIGHT_GLSL reads, one set for every material: places and ways in eye space, feet. */
const uniforms = {
  alUp: { value: new THREE.Vector3(0, 0, 1) },
  alSunAt: { value: new THREE.Vector3(0, 0, 1) },
  alSunColour: { value: new THREE.Vector3() },
  /** Per-channel multiplier on interior room ambient light, clamped [0, 2]. */
  alRoomScale: { value: new THREE.Vector3(1, 1, 1) },
  alLampOn: { value: 0 },
  alLampAt: { value: new THREE.Vector3() },
  alLampColour: { value: new THREE.Vector3() },
  /** kL and kQ. */
  alLampFall: { value: new THREE.Vector2(1, 1) },
  alLampToward: { value: new THREE.Vector3(0, 0, -1) },
  /** The cosines of the cone's edge and of where it is full. */
  alLampCone: { value: new THREE.Vector2(-1, 0) },
  alBlasts: { value: 0 },
  /** Place, and kQ. */
  alBlastAt: { value: Array.from({ length: MOST_BLASTS }, () => new THREE.Vector4()) },
  /** Color, and kL. */
  alBlastColour: { value: Array.from({ length: MOST_BLASTS }, () => new THREE.Vector4()) },
  alModLights: { value: 0 },
  /** Eye-space position, and kQ. */
  alModLightAt: { value: Array.from({ length: MOST_MOD_LIGHTS }, () => new THREE.Vector4()) },
  /** RGB clamped [0, 4], and kL. */
  alModLightColour: { value: Array.from({ length: MOST_MOD_LIGHTS }, () => new THREE.Vector4()) },
  /** Eye-space normalized direction, and cosInner. */
  alModLightDir: { value: Array.from({ length: MOST_MOD_LIGHTS }, () => new THREE.Vector4(0, 0, -1, -1)) },
  /** x = cosOuter, y = rangeFt. */
  alModLightCone: { value: Array.from({ length: MOST_MOD_LIGHTS }, () => new THREE.Vector4(-1, 0, 0, 0)) },
};
export const aboardUniforms = (): typeof uniforms => uniforms;

const sunAt = new THREE.Vector3(0, 0, 1);

/** The sun: the way to it in the ship's frame, at length 1, and its light. */
export function setSun(at: readonly [number, number, number], colour: readonly [number, number, number]): void {
  sunAt.set(...at);
  uniforms.alSunColour.value.set(...colour);
}

/** The light they wear, `at` and `toward` in the eye's own frame, so that it goes with the eye between two ticks; null when it is off. `full` and `edge` are the cosines of its cone. */
export function setLamp(t: { readonly at: THREE.Vector3; readonly colour: readonly [number, number, number]; readonly kq: number; readonly kl: number; readonly toward: THREE.Vector3; readonly full: number; readonly edge: number } | null): void {
  uniforms.alLampOn.value = t ? 1 : 0;
  if (!t) return;
  uniforms.alLampAt.value.copy(t.at);
  uniforms.alLampColour.value.set(...t.colour);
  uniforms.alLampFall.value.set(t.kl, t.kq);
  uniforms.alLampToward.value.copy(t.toward);
  uniforms.alLampCone.value.set(t.edge, t.full);
}

let blasts: readonly Blast[] = [];
/** The lights of shots and bursts in the next picture, MOST_BLASTS at the most; none from here on with an empty list. */
export function setBlasts(all: readonly Blast[]): void {
  blasts = all.slice(0, MOST_BLASTS);
  uniforms.alBlasts.value = blasts.length;
}

let modLights: readonly ModLightInput[] = [];
/** Sets up to MOST_MOD_LIGHTS (16) dynamic mod lights; computes exact kL/kQ and clamps RGB to [0, 4]. */
export function setModLights(all: readonly ModLightInput[]): void {
  modLights = all.slice(0, MOST_MOD_LIGHTS);
  uniforms.alModLights.value = modLights.length;
  for (let i = 0; i < modLights.length; i++) {
    const l = modLights[i]!;
    const { kL, kQ } = modLightFalloff(l.rangeFt);
    const len = l.dir.length();
    const dx = len > 1e-6 ? l.dir.x / len : 0;
    const dy = len > 1e-6 ? l.dir.y / len : 0;
    const dz = len > 1e-6 ? l.dir.z / len : -1;
    uniforms.alModLightAt.value[i]!.set(l.at.x, l.at.y, l.at.z, kQ);
    uniforms.alModLightColour.value[i]!.set(clampRgb(l.rgb[0], 4), clampRgb(l.rgb[1], 4), clampRgb(l.rgb[2], 4), kL);
    uniforms.alModLightDir.value[i]!.set(dx, dy, dz, l.cosInner);
    uniforms.alModLightCone.value[i]!.set(l.cosOuter, Math.max(l.rangeFt, 1), 0, 0);
  }
}

/** Sets the interior room ambient light scale multiplier, clamped [0, 2] per channel. */
export function setRoomLightScale(r: number, g: number, b: number): void {
  uniforms.alRoomScale.value.set(clampRgb(r, 2), clampRgb(g, 2), clampRgb(b, 2));
}

/** Before each draw: the ship's up (SetAmbientLightUp, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:18064) and the sun as the eye has them. */
export function placeAboardLight(shipToWorld: THREE.Matrix4, worldToEye: THREE.Matrix4): void {
  const m = new THREE.Matrix4().multiplyMatrices(worldToEye, shipToWorld);
  uniforms.alUp.value.set(0, 0, 1).transformDirection(m);
  uniforms.alSunAt.value.copy(sunAt).transformDirection(m);
  blasts.forEach((b, i) => {
    const at = b.at.clone().applyMatrix4(m);
    uniforms.alBlastAt.value[i]!.set(at.x, at.y, at.z, b.kq);
    uniforms.alBlastColour.value[i]!.set(...b.colour, b.kl);
  });
  const tmpAt = new THREE.Vector3();
  const tmpDir = new THREE.Vector3();
  modLights.forEach((l, i) => {
    tmpAt.copy(l.at).applyMatrix4(m);
    tmpDir.copy(l.dir);
    if (tmpDir.lengthSq() > 1e-12) tmpDir.transformDirection(m);
    else tmpDir.set(0, 0, -1);
    const { kL, kQ } = modLightFalloff(l.rangeFt);
    uniforms.alModLightAt.value[i]!.set(tmpAt.x, tmpAt.y, tmpAt.z, kQ);
    uniforms.alModLightColour.value[i]!.set(clampRgb(l.rgb[0], 4), clampRgb(l.rgb[1], 4), clampRgb(l.rgb[2], 4), kL);
    uniforms.alModLightDir.value[i]!.set(tmpDir.x, tmpDir.y, tmpDir.z, l.cosInner);
    uniforms.alModLightCone.value[i]!.set(l.cosOuter, Math.max(l.rangeFt, 1), 0, 0);
  });
}

/** What the vertex shader hands on. The corner's normal goes through the model-view matrix itself, as in OpenShoresMain@063e763 src/lib/graphics/resources/shaders/Sc.v.glsl:59. */
export const ABOARD_VERTEX_GLSL = [
  `attribute vec4 ${ROOM_LIGHT_ATTRIBUTE};`,
  `attribute vec3 ${ROOM_GLOW_ATTRIBUTE};`,
  'varying vec3 vEyeP;',
  'varying vec3 vEyeN;',
  'varying vec2 vShine;',
  'varying vec4 vRoomLight;',
  'varying vec3 vRoomGlow;',
].join('\n');

/**
 * computeLighting at a pixel (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/H_SunLight.glsl:206-384): the ambient by how far the
 * normal turns up, the sun where the room lets it in, and the lamp by its fall 1 / (kL d + kQ d²) and its cone, each with its shine, clamped to 0 to 1.
 * The sun is so far away that its light comes one way and at one strength; its disk, a quarter of a degree, is left out. Shadows are off
 * in the client unless the player turns them on, so a lamp shines through walls (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:297-311).
 *
 * `aboardDither` is the game's own noise of one step (H_Dither.glsl), without which near-darkness falls into bands.
 */
export const ABOARD_LIGHT_GLSL = [
  'varying vec3 vEyeP;',
  'varying vec3 vEyeN;',
  'varying vec2 vShine;',
  'varying vec4 vRoomLight;',
  'varying vec3 vRoomGlow;',
  'uniform vec3 alUp;',
  'uniform vec3 alSunAt;',
  'uniform vec3 alSunColour;',
  'uniform vec3 alRoomScale;',
  'uniform float alLampOn;',
  'uniform vec3 alLampAt;',
  'uniform vec3 alLampColour;',
  'uniform vec2 alLampFall;',
  'uniform vec3 alLampToward;',
  'uniform vec2 alLampCone;',
  'uniform int alBlasts;',
  `uniform vec4 alBlastAt[ ${MOST_BLASTS} ];`,
  `uniform vec4 alBlastColour[ ${MOST_BLASTS} ];`,
  'uniform int alModLights;',
  `uniform vec4 alModLightAt[ ${MOST_MOD_LIGHTS} ];`,
  `uniform vec4 alModLightColour[ ${MOST_MOD_LIGHTS} ];`,
  `uniform vec4 alModLightDir[ ${MOST_MOD_LIGHTS} ];`,
  `uniform vec4 alModLightCone[ ${MOST_MOD_LIGHTS} ];`,
  'float aboardShare( vec3 N, vec3 L, vec3 V ) {',
  '\tfloat NdotL = dot( N, L );',
  '\tif ( NdotL <= 0.0 ) return 0.0;',
  '\tfloat spec = vShine.x >= 1.0 ? pow( max( 0.0, dot( N, normalize( L + V ) ) ), vShine.x ) : 0.0;',
  '\treturn NdotL + spec * vShine.y;',
  '}',
  'vec3 aboardLight() {',
  '\tvec3 N = normalize( vEyeN );',
  '\tvec3 V = normalize( - vEyeP );',
  '\tfloat sunsBlocked = mod( floor( vRoomLight.w + 0.5 ), 2.0 );',
  '\tfloat isInterior = step( 1.5, vRoomLight.w );',
  '\tvec3 sum = ( isInterior > 0.5 ? vRoomLight.rgb * alRoomScale : vRoomLight.rgb ) * ( dot( N, alUp ) + 1.0 ) / 2.0;',
  '\tif ( sunsBlocked < 0.5 ) sum += alSunColour * aboardShare( N, alSunAt, V );',
  '\tif ( alLampOn > 0.5 ) {',
  '\t\tvec3 to = alLampAt - vEyeP;',
  '\t\tfloat d = max( length( to ), 1e-4 );',
  '\t\tsum += alLampColour * aboardShare( N, to / d, V ) * smoothstep( alLampCone.x, alLampCone.y, dot( - to / d, alLampToward ) ) / ( alLampFall.x * d + alLampFall.y * d * d );',
  '\t}',
  `\tfor ( int i = 0; i < ${MOST_BLASTS}; i ++ ) {`,
  '\t\tif ( i >= alBlasts ) break;',
  '\t\tvec3 to = alBlastAt[ i ].xyz - vEyeP;',
  '\t\tfloat d = max( length( to ), 1e-4 );',
  '\t\tsum += alBlastColour[ i ].rgb * aboardShare( N, to / d, V ) / ( alBlastColour[ i ].w * d + alBlastAt[ i ].w * d * d );',
  '\t}',
  `\tfor ( int i = 0; i < ${MOST_MOD_LIGHTS}; i ++ ) {`,
  '\t\tif ( i >= alModLights ) break;',
  '\t\tvec3 to = alModLightAt[ i ].xyz - vEyeP;',
  '\t\tfloat d = max( length( to ), 1e-4 );',
  '\t\tvec3 L = to / d;',
  '\t\tfloat share = aboardShare( N, L, V );',
  '\t\tif ( share <= 0.0 ) continue;',
  '\t\tfloat cone = 1.0;',
  '\t\tif ( alModLightCone[ i ].x > -0.999 ) {',
  '\t\t\tfloat over = dot( - L, alModLightDir[ i ].xyz ) - alModLightCone[ i ].x;',
  '\t\t\tfloat wide = alModLightDir[ i ].w - alModLightCone[ i ].x;',
  '\t\t\tfloat t = wide <= 1e-5 ? ( over > 0.0 ? 1.0 : 0.0 ) : clamp( over / wide, 0.0, 1.0 );',
  '\t\t\tcone = t * t * ( 3.0 - 2.0 * t );',
  '\t\t}',
  '\t\tfloat denom = alModLightColour[ i ].w * d + alModLightAt[ i ].w * d * d;',
  '\t\tsum += alModLightColour[ i ].rgb * share * cone / max( denom, 1e-4 );',
  '\t}',
  '\treturn clamp( sum, 0.0, 1.0 );',
  '}',
  'vec3 aboardDither( vec3 c ) {',
  '\tfloat n = fract( 52.9829189 * fract( dot( gl_FragCoord.xy, vec2( 0.06711056, 0.00583715 ) ) ) );',
  '\treturn clamp( c + ( n * 2.0 - 1.0 ) / 255.0, 0.0, 1.0 );',
  '}',
].join('\n');
