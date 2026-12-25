// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The light on a finished ship, for the look "As in game": each part's ambient light by its room, from the ship's up; the
// designer's three suns where they come in; and the ship's own light outside. Which light falls on which part is core's answer
// (questions.lookShip), and a render of the Preview adds it up the same way (rust: render/lighting.rs `compute_lighting`). Nothing
// here goes by the camera but the shine on a polished face, as in the game. No DOM.
import * as THREE from 'three';
import type { ShipLamp } from '@drydock-soh/core/api';
import { SUN_SUM_GLSL, SUNS_GLSL } from './designer-light';
import { ROOM_GLOW_ATTRIBUTE, ROOM_LIGHT_ATTRIBUTE, ROOM_UP_ATTRIBUTE } from './room-light';

export { ROOM_UP_ATTRIBUTE };

/** The uniforms SHIP_LIGHT_GLSL reads beside the suns' (designer-light.ts), one set for every material: places and ways in eye space, feet. */
const uniforms = {
  slToEye: { value: new THREE.Matrix3() },
  slLampAt: { value: new THREE.Vector3() },
  slLampColour: { value: new THREE.Vector3() },
  /** kL and kQ. */
  slLampFall: { value: new THREE.Vector2(1, 1) },
  slLampToward: { value: new THREE.Vector3(0, 0, -1) },
  /** The cosines of the cone's edge and of where it is full. */
  slLampCone: { value: new THREE.Vector2(-1, -1) },
};
export const shipUniforms = (): typeof uniforms => uniforms;

const lampAt = new THREE.Vector3();
const lampToward = new THREE.Vector3(0, 0, -1);

/** The ship's own light, as the design has it. */
export function setShipLamp(l: ShipLamp): void {
  lampAt.set(...l.at);
  lampToward.set(...l.toward);
  uniforms.slLampColour.value.set(...l.color);
  uniforms.slLampFall.value.set(l.kL, l.kQ);
  uniforms.slLampCone.value.set(l.cosOuter, l.cosInner);
}

/** Before each draw: the ship's directions and its light as the eye has them. The suns are placed apart (placeDesignerLight). */
export function placeShipLight(shipToWorld: THREE.Matrix4, worldToEye: THREE.Matrix4): void {
  const m = new THREE.Matrix4().multiplyMatrices(worldToEye, shipToWorld);
  uniforms.slToEye.value.setFromMatrix4(m);
  uniforms.slLampAt.value.copy(lampAt).applyMatrix4(m);
  uniforms.slLampToward.value.copy(lampToward).transformDirection(m);
}

/**
 * computeLighting at a corner (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/H_SunLight.glsl:206-384), as core has it: the
 * ambient by how far the normal turns to `up`, the suns, and the ship's light by its fall and cone, clamped to 0 to 1. `room.w`
 * says which of them reach the part: 1 for the suns and 2 for the light.
 */
export const SHIP_LIGHT_GLSL = [
  ...SUNS_GLSL,
  `attribute vec4 ${ROOM_LIGHT_ATTRIBUTE};`,
  `attribute vec3 ${ROOM_GLOW_ATTRIBUTE};`,
  `attribute vec3 ${ROOM_UP_ATTRIBUTE};`,
  'varying vec3 vShipLight;',
  'varying vec3 vRoomGlow;',
  'uniform mat3 slToEye;',
  'uniform vec3 slLampAt;',
  'uniform vec3 slLampColour;',
  'uniform vec2 slLampFall;',
  'uniform vec3 slLampToward;',
  'uniform vec2 slLampCone;',
  'vec3 shipSuns( vec3 P, vec3 N, vec3 V, float shine, float reflectivity ) {',
  '\tvec3 sum = vec3( 0.0 );',
  ...SUN_SUM_GLSL,
  '\treturn sum;',
  '}',
  'vec3 shipLamp( vec3 P, vec3 N, vec3 V, float shine, float reflectivity ) {',
  '\tvec3 to = slLampAt - P;',
  '\tfloat d = length( to );',
  '\tif ( d <= 0.0 ) return vec3( 0.0 );',
  '\tvec3 L = to / d;',
  '\tfloat NdotL = dot( N, L );',
  '\tif ( NdotL <= 0.0 ) return vec3( 0.0 );',
  '\tfloat k = NdotL + ( shine >= 1.0 ? pow( max( 0.0, dot( N, normalize( L + V ) ) ), shine ) * reflectivity : 0.0 );',
  '\tk /= slLampFall.x * d + slLampFall.y * d * d;',
  '\tif ( slLampCone.x > -1.0 || slLampCone.y > -1.0 ) {',
  '\t\tfloat over = dot( - L, slLampToward ) - slLampCone.x;',
  '\t\tfloat wide = slLampCone.y - slLampCone.x;',
  '\t\tfloat t = wide == 0.0 ? ( over > 0.0 ? 1.0 : 0.0 ) : clamp( over / wide, 0.0, 1.0 );',
  '\t\tk *= t * t * ( 3.0 - 2.0 * t );',
  '\t}',
  '\treturn slLampColour * k;',
  '}',
  'vec3 shipLight( vec3 P, vec3 N, float shine, float reflectivity, vec4 room, vec3 up ) {',
  '\tvec3 V = isOrthographic ? vec3( 0.0, 0.0, 1.0 ) : normalize( -P );',
  '\tvec3 sum = room.rgb * ( dot( N, normalize( slToEye * up ) ) + 1.0 ) / 2.0;',
  '\tif ( mod( room.w, 2.0 ) > 0.5 ) sum += shipSuns( P, N, V, shine, reflectivity );',
  '\tif ( room.w > 1.5 ) sum += shipLamp( P, N, V, shine, reflectivity );',
  '\treturn clamp( sum, 0.0, 1.0 );',
  '}',
].join('\n');

/** What the pixel takes of it. */
export const SHIP_FRAGMENT_GLSL = 'varying vec3 vShipLight;\nvarying vec3 vRoomGlow;';
