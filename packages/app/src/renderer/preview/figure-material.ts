// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// How a person's skin is drawn: the game's body shader with its light worked out at each pixel (OpenShoresMain@063e763
// src/lib/graphics/resources/shaders/Body.v.glsl, Body.f.glsl), for many people at once. No DOM.
//
// Where the game sends 61 matrices for each body it draws, all who wear the same are one draw here: a texture has a row for each of
// them (PEOPLE_ROW), and the vertex shader reads its bones from the row of its instance.
//
// The sun and the suit's light are the ship's own uniforms (view/room-light.ts), placed before each draw by the viewport. What differs from
// the ship's faces, as in the game: the ambient falls to 0.15 from below and not to 0, up is the person's own, the shine is weaker, and
// nothing is dithered.
import * as THREE from 'three';
import { PREVIEW_BONES, type FigureSkin } from '@drydock-soh/core-rs';
import { aboardUniforms } from '../view/room-light';

/** A row of the people's texture, in texels of four numbers: three rows of a matrix for each bone, three for where they stand in the ship, and their light: r, g, b and how much of the sun reaches them. */
export const PEOPLE_ROW = PREVIEW_BONES * 3 + 4;
export const PLACE_TEXEL = PREVIEW_BONES * 3;
export const LIGHT_TEXEL = PLACE_TEXEL + 3;
/** Extended row layout for API 1.3 multi-archetype actors: adds primary & secondary accent RGBA texels without disturbing legacy PEOPLE_ROW=187. */
export const ACTOR_ACCENT1_TEXEL = PEOPLE_ROW;
export const ACTOR_ACCENT2_TEXEL = PEOPLE_ROW + 1;
export const ACTOR_ROW = PEOPLE_ROW + 2;

/** Before what of the ship is see-through, which has 0, and after the sky (sky.ts), as the game draws all bodies before the ship's glass. */
const SEE_THROUGH_ORDER = -1;

const VERTEX = `
attribute vec2 shineTop;
attribute vec4 boneIndex;
attribute vec4 boneWeight;
uniform highp sampler2D people;
varying vec3 vP;
varying vec3 vN;
varying vec3 vUp;
varying vec2 vUv2;
varying vec2 vShineTop;
varying vec4 vLight;
varying vec4 vAccent1;
varying vec4 vAccent2;

vec4 cell( int x ) { return texelFetch( people, ivec2( x, gl_InstanceID ), 0 ); }

void main() {
	vec3 p = vec3( 0.0 );
	vec3 n = vec3( 0.0 );
	for ( int i = 0; i < 4; i ++ ) {
		if ( boneWeight[ i ] == 0.0 ) continue;
		int b = int( boneIndex[ i ] + 0.5 ) * 3;
		vec4 x = cell( b );
		vec4 y = cell( b + 1 );
		vec4 z = cell( b + 2 );
		p += boneWeight[ i ] * vec3( dot( x, vec4( position, 1.0 ) ), dot( y, vec4( position, 1.0 ) ), dot( z, vec4( position, 1.0 ) ) );
		n += boneWeight[ i ] * vec3( dot( x.xyz, normal ), dot( y.xyz, normal ), dot( z.xyz, normal ) );
	}
	vec4 x = cell( ${PLACE_TEXEL} );
	vec4 y = cell( ${PLACE_TEXEL + 1} );
	vec4 z = cell( ${PLACE_TEXEL + 2} );
	vec4 eye = modelViewMatrix * vec4( dot( x, vec4( p, 1.0 ) ), dot( y, vec4( p, 1.0 ) ), dot( z, vec4( p, 1.0 ) ), 1.0 );
	vP = eye.xyz;
	vN = normalize( mat3( modelViewMatrix ) * vec3( dot( x.xyz, n ), dot( y.xyz, n ), dot( z.xyz, n ) ) );
	vUp = normalize( mat3( modelViewMatrix ) * vec3( x.z, y.z, z.z ) );
	vUv2 = uv;
	vShineTop = shineTop;
	vLight = cell( ${LIGHT_TEXEL} );
#if USE_ACCENT_MASK == 1
	vAccent1 = cell( ${ACTOR_ACCENT1_TEXEL} );
	vAccent2 = cell( ${ACTOR_ACCENT2_TEXEL} );
#else
	vAccent1 = vec4( 1.0 );
	vAccent2 = vec4( 1.0 );
#endif
	gl_Position = projectionMatrix * eye;
}`;

/** The gloss is AuGLSLShader's own (OpenShoresMain@063e763 src/lib/graphics/auglsl.cpp:2660-2661), of skin and of cloth. The sun's disk is left out, as in room-light.ts. */
const FRAGMENT = `
uniform sampler2D skinMap;
uniform sampler2D clothesMap;
uniform sampler2D maskMap;
uniform vec4 skinOffset;
uniform vec3 clothesOffsetWear;
uniform vec3 glow;
uniform vec3 alSunAt;
uniform vec3 alSunColour;
uniform float alLampOn;
uniform vec3 alLampAt;
uniform vec3 alLampColour;
uniform vec2 alLampFall;
uniform vec3 alLampToward;
uniform vec2 alLampCone;
varying vec3 vP;
varying vec3 vN;
varying vec3 vUp;
varying vec2 vUv2;
varying vec2 vShineTop;
varying vec4 vLight;
varying vec4 vAccent1;
varying vec4 vAccent2;

float share( vec3 N, vec3 L, vec3 V, float gloss ) {
	float NdotL = dot( N, L );
	if ( NdotL <= 0.0 ) return 0.0;
	return NdotL + ( vShineTop.x >= 1.0 ? pow( max( 0.0, dot( N, normalize( L + V ) ) ), vShineTop.x ) * gloss : 0.0 );
}

void main() {
	vec4 skin = mix( texture2D( skinMap, vUv2 + skinOffset.zw ), texture2D( skinMap, vUv2 + skinOffset.xy ), vShineTop.y );
	vec4 cloth = texture2D( clothesMap, vUv2 + clothesOffsetWear.xy );
#if USE_ACCENT_MASK == 1
	vec4 mask = texture2D( maskMap, vUv2 + clothesOffsetWear.xy );
	float m1 = clamp( mask.r, 0.0, 1.0 ) * vAccent1.a;
	float m2 = clamp( mask.g, 0.0, 1.0 ) * vAccent2.a;
	cloth.rgb = mix( cloth.rgb, cloth.rgb * vAccent1.rgb, m1 );
	cloth.rgb = mix( cloth.rgb, cloth.rgb * vAccent2.rgb, m2 );
#endif
	float clothes = clothesOffsetWear.z <= 1.0 ? clothesOffsetWear.z : cloth.a;
	vec4 c = mix( skin, cloth, clothes );
	if ( c.a < 0.15 ) discard;

	vec3 N = normalize( vN );
	vec3 V = normalize( - vP );
	float gloss = mix( 0.4, 0.1, clothes );
	vec3 light = mix( vLight.rgb * 0.15, vLight.rgb, ( dot( N, normalize( vUp ) ) + 1.0 ) / 2.0 );
	light += alSunColour * vLight.a * share( N, alSunAt, V, gloss );
	if ( alLampOn > 0.5 ) {
		vec3 to = alLampAt - vP;
		float d = max( length( to ), 1e-4 );
		light += alLampColour * share( N, to / d, V, gloss ) * smoothstep( alLampCone.x, alLampCone.y, dot( - to / d, alLampToward ) ) / ( alLampFall.x * d + alLampFall.y * d * d );
	}
	// The colors are the stored ones from the picture to the screen, as in the game.
	gl_FragColor = vec4( c.rgb * min( clamp( light, 0.0, 1.0 ) + glow, 1.5 ), SEE_THROUGH == 1 ? c.a : 1.0 );
}`;

/** The skin as the graphics card has it. `bone` and `faces` as in ops.ts FigureSkin. */
function geometryOf(s: FigureSkin): THREE.InstancedBufferGeometry {
  const g = new THREE.InstancedBufferGeometry();
  const shineTop = new Float32Array(s.shine.length * 2);
  s.shine.forEach((x, i) => {
    shineTop[i * 2] = x;
    shineTop[i * 2 + 1] = s.top[i]!;
  });
  g.setAttribute('position', new THREE.BufferAttribute(s.pos, 3));
  g.setAttribute('normal', new THREE.BufferAttribute(s.normal, 3));
  g.setAttribute('uv', new THREE.BufferAttribute(s.uv, 2));
  g.setAttribute('shineTop', new THREE.BufferAttribute(shineTop, 2));
  g.setAttribute('boneIndex', new THREE.BufferAttribute(s.bone, 4));
  g.setAttribute('boneWeight', new THREE.BufferAttribute(s.weight, 4));
  g.setIndex(new THREE.BufferAttribute(s.faces, 1));
  g.instanceCount = 0;
  return g;
}

/** Piece `s` for all who have it: `people` is the texture of their rows, `picture` gives one of the skin's by its file. The caller frees the pictures; the geometry and the material are the mesh's own. */
export function skinMesh(
  s: FigureSkin,
  people: THREE.IUniform<THREE.Texture | null>,
  picture: (file: string | null) => THREE.Texture,
  maskTexture?: THREE.Texture | null,
): THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial> {
  const { alSunAt, alSunColour, alLampOn, alLampAt, alLampColour, alLampFall, alLampToward, alLampCone } = aboardUniforms();
  const useMask = maskTexture !== undefined && maskTexture !== null;
  const material = new THREE.ShaderMaterial({
    vertexShader: VERTEX,
    fragmentShader: FRAGMENT,
    defines: { SEE_THROUGH: s.seeThrough ? 1 : 0, USE_ACCENT_MASK: useMask ? 1 : 0 },
    uniforms: {
      alSunAt, alSunColour, alLampOn, alLampAt, alLampColour, alLampFall, alLampToward, alLampCone,
      people,
      skinMap: { value: picture(s.skin) },
      clothesMap: { value: picture(s.clothes) },
      maskMap: { value: useMask ? maskTexture : picture(null) },
      skinOffset: { value: new THREE.Vector4().fromArray(s.skinOffset) },
      clothesOffsetWear: { value: new THREE.Vector3().fromArray(s.clothesOffsetWear) },
      glow: { value: new THREE.Vector3().fromArray(s.glow) },
    },
    side: THREE.FrontSide,
    transparent: s.seeThrough,
    // The game's blending leaves depth on (Au3dsGLSLVAO::DrawGLBlend, OpenShoresMain@063e763 src/lib/data/designs/au3dsglsl.h:277-288).
    depthWrite: true,
    toneMapped: false,
  });
  const mesh = new THREE.Mesh(geometryOf(s), material);
  // The people are in the texture: three knows neither where the mesh is nor what a ray could meet.
  mesh.frustumCulled = false;
  mesh.raycast = () => undefined;
  if (s.seeThrough) mesh.renderOrder = SEE_THROUGH_ORDER;
  return mesh;
}
