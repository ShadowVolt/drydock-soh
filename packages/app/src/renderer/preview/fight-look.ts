// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The shaders of a fight, from the game's (OpenShoresMain@063e763 src/lib/graphics/resources/shaders: SpriteSize, Texture, ModelTex, ShieldHits): sprites, streaks of light, models of rounds and flashes, and the bubbles. fight-view.ts fills them. Colors are the
// stored ones, from the picture to the screen.
//
// **Everything is drawn twice, in two halves.** What is far has the flight's projection without an end (flying-look.ts), and its depth is forgotten before the ship is drawn (flying.ts); what is near is drawn among the ship. `span` says from
// where to where a half reaches, in feet before the eye: a beam that leaves the ship's own gun is cut there, and no part of it is drawn in both.
//
// **One blending for all:** what the picture gives, already multiplied by its alpha, and what is behind less that alpha. With an alpha of 0 light is added; so sprites that add and smoke that covers differ by a number alone. No material here
// is `transparent` in the far half: three would draw it after the ship.
import * as THREE from 'three';
import { ABOARD_LIGHT_GLSL, aboardUniforms } from '../view/room-light';
import { SHAPES } from './fight-shapes';

/** From the eye to the picture, in pixels, of the window the game sizes its sprites for (view/ship-glow.ts). */
const WINDOW_FOCAL = 720 / Math.tan(Math.PI / 6);

/** Of one half: the near plane of the projection without an end, 0 for the camera's own; and from where to where it reaches. */
export interface Half {
  readonly farNear: THREE.IUniform<number>;
  readonly span: THREE.IUniform<THREE.Vector2>;
}
type Shared = Readonly<Record<string, THREE.IUniform>>;

const material = (half: Half, near: boolean, uniforms: Shared, vertexShader: string, fragmentShader: string, more: THREE.ShaderMaterialParameters = {}): THREE.ShaderMaterial =>
  new THREE.ShaderMaterial({
    toneMapped: false, depthWrite: false, transparent: near,
    blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
    uniforms: { ...uniforms, farNear: half.farNear, span: half.span },
    vertexShader: `uniform float farNear;\nuniform vec2 span;\n${vertexShader}`,
    fragmentShader: `uniform vec2 span;\n${fragmentShader}`,
    ...more,
  });

const PLACED = '\tgl_Position = projectionMatrix * v;\n\tif ( farNear > 0.0 ) gl_Position.z = gl_Position.w - 2.0 * farNear;';

/** SpriteSize.v.glsl and .f.glsl on squares that face the eye, as cards differ in how large they draw a point. Like a point, a sprite is gone once its middle leaves the picture; it is in the half its middle is in. */
export const spriteMaterial = (half: Half, near: boolean, own: { readonly map: THREE.IUniform; readonly adds: THREE.IUniform<number> }): THREE.ShaderMaterial =>
  material(half, near, own, `attribute vec3 at;
attribute float size;
attribute vec4 tint;
varying vec2 vAt;
varying vec4 vTint;
void main() {
	vec4 v = modelViewMatrix * vec4( at, 1.0 );
	float away = - v.z;
	vAt = position.xy * 0.5 + 0.5;
	vTint = tint;
	float px = min( 2048.0, min( size, size / ( 0.2 * ( max( away, 0.0 ) + 1.0 ) ) ) );
	vec4 middle = projectionMatrix * v;
	v.xy += position.xy * ( 0.5 * px * away / ${WINDOW_FOCAL.toFixed(4)} );
${PLACED}
	// Its middle isn't in the picture, or not in this half.
	if ( away <= 0.05 || any( greaterThan( abs( middle.xy ), vec2( middle.w ) ) ) || away < span.x || away >= span.y ) gl_Position = vec4( 0.0, 0.0, 2.0, 1.0 );
}`, `uniform sampler2D map;
uniform float adds;
varying vec2 vAt;
varying vec4 vTint;
void main() {
	// Not to the very edge, where the picture would begin again.
	vec4 c = texture2D( map, clamp( vAt, 0.008, 0.992 ) ) * vTint;
	gl_FragColor = vec4( c.rgb * c.a, adds > 0.5 ? 0.0 : min( c.a, 1.0 ) );
}`);

/**
 * Texture.f.glsl on a flat strip from one place to another. The strip lies square to the way the eye looks, not to the way from the eye to it, so one that is seen along its length may stand on its edge (`vNormal`, psweaponeffect.cpp:74, psenginetrail.cpp:66,
 * psexplodeelectric.cpp:84 in OpenShoresMain@063e763 src/lib/global/effects).
 *
 * **Drawn without antialiasing, as the game's window has none** (src/app/clients/scene/main.cpp:85-116): a pixel is lit if its middle is on the strip, so a thin one breaks up into dots as it does there. For that the strip is drawn a pixel wider to each side and
 * what is past its edge is left out here.
 *
 * `across`: 0, the picture's u runs along the strip; 1, its v does, as on lightning, of which the game draws only the half on one side of the strip's diagonal.
 */
export const streakMaterial = (half: Half, near: boolean, own: { readonly map: THREE.IUniform; readonly across: THREE.IUniform<number>; readonly focal: THREE.IUniform<number> }): THREE.ShaderMaterial =>
  material(half, near, own, `attribute vec3 from;
attribute vec3 to;
attribute vec2 wide;
attribute vec2 run;
attribute vec4 tint;
uniform float focal;
varying vec3 vAt;
varying vec4 vTint;
varying float vAway;
void main() {
	vec3 a = ( modelViewMatrix * vec4( from, 1.0 ) ).xyz;
	vec3 b = ( modelViewMatrix * vec4( to, 1.0 ) ).xyz;
	vec3 along = b - a;
	vec2 side = vec2( along.y, - along.x );
	float off = length( side );
	side = off > 1e-6 * length( along ) ? side / off : vec2( 1.0, 0.0 );
	vec4 v = vec4( mix( a, b, position.y ), 1.0 );
	vAway = - v.z;
	float half_ = mix( wide.x, wide.y, position.y );
	// How the strip runs on the screen: where it is seen along its length, its edge there is nearly along its side.
	vec2 seen = b.xy * a.z - a.xy * b.z;
	float square = max( 0.05, abs( dot( side, vec2( seen.y, - seen.x ) ) ) / max( length( seen ), 1e-6 ) );
	float more = max( vAway, 0.05 ) / ( focal * square );
	float off_ = position.x * ( half_ + more );
	v.xy += side * off_;
	vAt = vec3( mix( run.x, run.y, position.y ), off_, half_ );
	vTint = tint;
${PLACED}
}`, `uniform sampler2D map;
uniform float across;
varying vec3 vAt;
varying vec4 vTint;
varying float vAway;
void main() {
	if ( vAway < span.x || vAway >= span.y || abs( vAt.y ) > vAt.z ) discard;
	vec2 at = vec2( vAt.x, vAt.y / max( vAt.z, 1e-5 ) * 0.5 + 0.5 );
	if ( across > 0.5 && at.y > 1.0 - at.x ) discard;
	at = clamp( at, 0.008, 0.992 );
	vec4 c = texture2D( map, across > 0.5 ? at.yx : at ) * vTint;
	gl_FragColor = vec4( c.rgb * c.a, 0.0 );
}`, { side: THREE.DoubleSide });

/** What a model of the game's needs of the place: the light outside (red, green, blue, and 1 where no sun comes in), and the fog, its color and in the fourth how thick it is, a foot. */
export interface OfPlace {
  readonly outside: THREE.IUniform<THREE.Vector4>;
  readonly fog: THREE.IUniform<THREE.Vector4>;
}

/**
 * ModelTex.v.glsl and .f.glsl for the game's models: a round, or with `flash` the light at a gun's mouth, which is added and is lit like the rest. By the light aboard (view/room-light.ts), but that of the place never falls under 15 in 100.
 * Each has its place, its turn, how many times as large it is, and its alpha. A model is in the half its middle is in.
 */
export const modelMaterial = (half: Half, near: boolean, own: { readonly map: THREE.IUniform } & OfPlace, flash: boolean): THREE.ShaderMaterial =>
  material(half, near, { ...aboardUniforms(), ...own }, `attribute vec3 at;
attribute vec4 turn;
attribute vec2 look;
uniform vec4 outside;
varying vec2 vAt;
varying float vAlpha;
varying vec3 vEyeP;
varying vec3 vEyeN;
varying vec2 vShine;
varying vec4 vRoomLight;
varying vec3 vRoomGlow;
vec3 turned( vec3 p ) { return p + 2.0 * cross( turn.xyz, cross( turn.xyz, p ) + turn.w * p ); }
void main() {
	vec4 v = modelViewMatrix * vec4( at + turned( position ) * look.x, 1.0 );
	float away = - ( modelViewMatrix * vec4( at, 1.0 ) ).z;
	vAt = uv;
	vAlpha = look.y;
	vEyeP = v.xyz;
	vEyeN = ( modelViewMatrix * vec4( turned( normal ), 0.0 ) ).xyz;
	vShine = vec2( 0.0 );
	vRoomLight = outside;
	vRoomGlow = vec3( 0.0 );
${PLACED}
	if ( away < span.x || away >= span.y ) gl_Position = vec4( 0.0, 0.0, 2.0, 1.0 );
}`, `uniform sampler2D map;
uniform vec4 fog;
varying vec2 vAt;
varying float vAlpha;
${ABOARD_LIGHT_GLSL}
void main() {
	vec4 c = texture2D( map, vAt );
	c.a *= vAlpha;
	if ( c.a < 0.15 ) discard;
	vec3 light = aboardLight() + vRoomLight.rgb * 0.15 * ( 1.0 - dot( normalize( vEyeN ), alUp ) ) / 2.0;
	c.rgb *= min( light, vec3( 1.0 ) );
	float far = length( vEyeP ) * fog.w;
	c.rgb = mix( fog.rgb, c.rgb, exp( - far * far ) );
	gl_FragColor = ${flash ? 'vec4( c.rgb * c.a, 0.0 )' : 'vec4( aboardDither( c.rgb ), 1.0 )'};
}`, flash ? { side: THREE.DoubleSide } : { depthWrite: true, transparent: false });

/** MAX_SHIELD_HIT_EFFECTS (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/ShieldHits.f.glsl:10). */
export const SHIELD_HITS = 20;

export interface BubbleUniforms {
  readonly plain: THREE.IUniform;
  readonly scrambled: THREE.IUniform;
  readonly radii: THREE.IUniform<THREE.Vector3>;
  /** Front, back, left, right, top, bottom: ten times a side's share of its charge, and 1 while it is scrambled. */
  readonly sides: THREE.IUniform<THREE.Vector2[]>;
  readonly tint: THREE.IUniform<THREE.Vector3>;
  readonly offsets: THREE.IUniform<THREE.Vector2[]>;
  /** Where one was hit, from the middle, and how far it shows. */
  readonly hits: THREE.IUniform<THREE.Vector4[]>;
  /** For how many seconds more. */
  readonly lasts: THREE.IUniform<number[]>;
  readonly many: THREE.IUniform<number>;
  /** How much of it is drawn: all of it but where two share it (`veil`). */
  readonly share: THREE.IUniform<number>;
  /** The eye from the bubble's middle, in radii. */
  readonly eye: THREE.IUniform<THREE.Vector3>;
}
export const bubbleUniforms = (): BubbleUniforms => ({
  plain: { value: null },
  scrambled: { value: null },
  radii: { value: new THREE.Vector3(1, 1, 1) },
  sides: { value: Array.from({ length: 6 }, () => new THREE.Vector2()) },
  tint: { value: new THREE.Vector3() },
  offsets: { value: [0, 1, 2, 3].map(() => new THREE.Vector2()) },
  hits: { value: Array.from({ length: SHIELD_HITS }, () => new THREE.Vector4(0, 0, 0, 1)) },
  lasts: { value: new Array<number>(SHIELD_HITS).fill(0) },
  many: { value: 0 },
  share: { value: 1 },
  eye: { value: new THREE.Vector3() },
});

/**
 * ShieldHits.v.glsl and .f.glsl, the game's four passes in one. It is whole in one half: `farNear` is the target's, and there is no `span`.
 *
 * Its far wall, where the game leaves out no side (fight-view.ts): each of its passes writes depth, and lies a little before the last (augleffects.cpp:3718-3790). So behind a near wall the far one shows in the first pass alone, and there only where its face is drawn
 * before the near one's: the faces go up from the lowest row, and round in each (:3667-3709). An eye within sees one wall, in all four.
 *
 * `veil`: each color is added only as far as there is room left for it under white, so a bright sky behind keeps its color; before the dark it is the same. Not the game's, which adds all of it.
 */
export const bubbleMaterial = (farNear: THREE.IUniform<number>, own: BubbleUniforms, veil = false): THREE.ShaderMaterial =>
  material({ farNear, span: { value: new THREE.Vector2(0, Infinity) } }, false, { ...own }, `uniform vec3 radii;
varying vec2 vAt;
varying vec3 vFrom;
void main() {
	vAt = uv;
	vFrom = position * radii;
	vec4 v = modelViewMatrix * vec4( vFrom, 1.0 );
${PLACED}
}`, `uniform sampler2D plain;
uniform sampler2D scrambled;
uniform vec2 sides[ 6 ];
uniform vec3 tint;
uniform vec2 offsets[ 4 ];
uniform vec4 hits[ ${SHIELD_HITS} ];
uniform float lasts[ ${SHIELD_HITS} ];
uniform int many;
uniform float share;
uniform vec3 eye;
uniform vec3 radii;
varying vec2 vAt;
varying vec3 vFrom;
const float TURN = 6.283185307179586;
vec3 bright;
vec3 broken;
/** One side about its own direction. */
vec3 one( vec2 side, float n ) {
	return side.x * max( 0.0, ( n - 0.6 ) / 0.4 ) * ( side.y > 0.5 ? broken : bright );
}
/** How many of the four passes this wall is in. */
int passes() {
	if ( gl_FrontFacing ) return 4;
	vec3 at = vFrom / radii;
	vec3 way = normalize( at - eye );
	vec3 near = at - 2.0 * dot( at, way ) * way;
	if ( dot( near - eye, way ) <= 0.0 ) return 4;
	// Rows from below and columns round, 16 of each.
	float row = floor( vAt.y * 17.0 - 1.0 );
	float nearRow = floor( ( asin( clamp( near.z, -1.0, 1.0 ) ) / ( TURN / 2.0 ) + 0.5 ) * 16.0 );
	float nearColumn = floor( fract( atan( near.y, near.x ) / TURN + 1.0 / 16.0 ) * 16.0 );
	return row * 16.0 + floor( vAt.x * 16.0 ) < nearRow * 16.0 + nearColumn ? 1 : 0;
}
void main() {
	int all = passes();
	if ( all == 0 ) discard;
	vec3 a = vec3( 0.0 );
	vec3 b = vec3( 0.0 );
	for ( int i = 0; i < 4; i ++ ) {
		if ( i >= all ) break;
		a += texture2D( plain, vAt + offsets[ i ] ).rgb;
		b += texture2D( scrambled, vAt + offsets[ i ] ).rgb;
	}
	bright = a * tint;
	broken = b * tint.brg * 2.0;
	vec3 n = normalize( vFrom );
	vec3 c = one( n.x < 0.0 ? sides[ 2 ] : sides[ 3 ], abs( n.x ) ) + one( n.y < 0.0 ? sides[ 1 ] : sides[ 0 ], abs( n.y ) ) + one( n.z < 0.0 ? sides[ 5 ] : sides[ 4 ], abs( n.z ) );
	for ( int i = 0; i < ${SHIELD_HITS}; i ++ ) {
		if ( i >= many ) break;
		float k = 2.0 * max( 0.0, 1.0 - distance( hits[ i ].xyz, vFrom ) / hits[ i ].w );
		c += float( all ) * vec3( 2.0 * k, k, 0.0 ) * tint * k * lasts[ i ];
	}
	gl_FragColor = vec4( c * share, 0.0 );
}`, { side: THREE.FrontSide, ...(veil && { blendSrc: THREE.OneMinusDstColorFactor }) });

/** The game's ball for a bubble, of radius 1 (AuGLEffects::RenderShieldBubble, OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:3659-3712), its fronts outward as three has them. */
export function bubbleBall(): THREE.BufferGeometry {
  const N = 16;
  const position: number[] = [];
  const uv: number[] = [];
  const put = (i: number, j: number): void => {
    const [lat, lng] = [Math.PI * (i / N - 0.5), (2 * Math.PI * (j - 1)) / N];
    position.push(Math.cos(lng) * Math.cos(lat), Math.sin(lng) * Math.cos(lat), Math.sin(lat));
    uv.push(j / N, (i + 1) / (N + 1));
  };
  for (let i = 0; i < N; i++) {
    for (let j = 0; j < N; j++) for (const [di, dj] of [[0, 0], [0, 1], [1, 1], [1, 1], [1, 0], [0, 0]] as const) put(i + di, j + dj);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(position, 3));
  g.setAttribute('uv', new THREE.Float32BufferAttribute(uv, 2));
  return g;
}

/** One of the game's models (fight-shapes.ts). */
export function shapeOf(name: keyof typeof SHAPES): THREE.BufferGeometry {
  const [points, faces] = SHAPES[name].map((x) => Uint8Array.from(atob(x), (c) => c.charCodeAt(0)).buffer) as [ArrayBuffer, ArrayBuffer];
  const all = new THREE.InterleavedBuffer(new Float32Array(points), 8);
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.InterleavedBufferAttribute(all, 3, 0));
  g.setAttribute('normal', new THREE.InterleavedBufferAttribute(all, 3, 3));
  g.setAttribute('uv', new THREE.InterleavedBufferAttribute(all, 2, 6));
  g.setIndex(new THREE.BufferAttribute(new Uint16Array(faces), 1));
  return g;
}

/** The flash of a gun that fires along y: two sheets across each other, and the same a quarter as large to four sides (AuEffect::Render, OpenShoresMain@063e763 src/lib/atom/core/aueffect.cpp:676-800; the turn by 45 degrees: AuEffect::Rotation). */
export function flashShape(): THREE.BufferGeometry {
  const one = shapeOf('mFirePistol');
  const [at, normal, uv] = (['position', 'normal', 'uv'] as const).map((k) => one.getAttribute(k));
  const index = one.getIndex()!;
  const out = { position: [] as number[], normal: [] as number[], uv: [] as number[] };
  const aslant = new THREE.Matrix4().makeRotationY(Math.PI / 4);
  const side = (m: THREE.Matrix4): THREE.Matrix4 => aslant.clone().multiply(m).scale(new THREE.Vector3(0.25, 0.25, 0.25));
  const quarter = Math.PI / 2;
  const all = [aslant, side(new THREE.Matrix4().makeRotationX(quarter)), side(new THREE.Matrix4().makeRotationX(-quarter)), side(new THREE.Matrix4().makeRotationZ(quarter)), side(new THREE.Matrix4().makeRotationZ(-quarter))];
  const v = new THREE.Vector3();
  for (const m of all) {
    for (let i = 0; i < index.count; i++) {
      const k = index.getX(i);
      out.position.push(...v.fromBufferAttribute(at!, k).applyMatrix4(m));
      out.normal.push(...v.fromBufferAttribute(normal!, k).transformDirection(m));
      out.uv.push(uv!.getX(k), uv!.getY(k));
    }
  }
  one.dispose();
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(out.position, 3));
  g.setAttribute('normal', new THREE.Float32BufferAttribute(out.normal, 3));
  g.setAttribute('uv', new THREE.Float32BufferAttribute(out.uv, 2));
  return g;
}
