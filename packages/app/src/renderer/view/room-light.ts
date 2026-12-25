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

/** The room's ambient light, and 1 in w when no sun comes in. */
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

  set(ambient: readonly [number, number, number], sunsBlocked: boolean, glow: readonly [number, number, number] = [0, 0, 0]): void {
    write(this.light, [...ambient, sunsBlocked ? 1 : 0]);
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
/** The light of a shot or a burst: where, in the ship's frame, its color, and its fall 1 / (kL d + kQ d²). */
export interface Blast {
  readonly at: THREE.Vector3;
  readonly colour: readonly [number, number, number];
  readonly kl: number;
  readonly kq: number;
}

/** The uniforms ABOARD_LIGHT_GLSL reads, one set for every material: places and ways in eye space, feet. */
const uniforms = {
  alUp: { value: new THREE.Vector3(0, 0, 1) },
  alSunAt: { value: new THREE.Vector3(0, 0, 1) },
  alSunColour: { value: new THREE.Vector3() },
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
  'uniform float alLampOn;',
  'uniform vec3 alLampAt;',
  'uniform vec3 alLampColour;',
  'uniform vec2 alLampFall;',
  'uniform vec3 alLampToward;',
  'uniform vec2 alLampCone;',
  'uniform int alBlasts;',
  `uniform vec4 alBlastAt[ ${MOST_BLASTS} ];`,
  `uniform vec4 alBlastColour[ ${MOST_BLASTS} ];`,
  'float aboardShare( vec3 N, vec3 L, vec3 V ) {',
  '\tfloat NdotL = dot( N, L );',
  '\tif ( NdotL <= 0.0 ) return 0.0;',
  '\tfloat spec = vShine.x >= 1.0 ? pow( max( 0.0, dot( N, normalize( L + V ) ) ), vShine.x ) : 0.0;',
  '\treturn NdotL + spec * vShine.y;',
  '}',
  'vec3 aboardLight() {',
  '\tvec3 N = normalize( vEyeN );',
  '\tvec3 V = normalize( - vEyeP );',
  '\tvec3 sum = vRoomLight.rgb * ( dot( N, alUp ) + 1.0 ) / 2.0;',
  '\tif ( vRoomLight.w < 0.5 ) sum += alSunColour * aboardShare( N, alSunAt, V );',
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
  '\treturn clamp( sum, 0.0, 1.0 );',
  '}',
  'vec3 aboardDither( vec3 c ) {',
  '\tfloat n = fract( 52.9829189 * fract( dot( gl_FragCoord.xy, vec2( 0.06711056, 0.00583715 ) ) ) );',
  '\treturn clamp( c + ( n * 2.0 - 1.0 ) / 255.0, 0.0, 1.0 );',
  '}',
].join('\n');
