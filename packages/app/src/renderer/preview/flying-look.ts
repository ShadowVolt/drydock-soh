// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// How the ground, the sea and the air of a globe look: the shaders of flying.ts, from the game's (OpenShoresMain@063e763 src/lib/graphics/resources/shaders: TerrainLitFlora, H_TerrainLook, H_Land, WaterPlus, Atmosphere, AtmScatter).
// Colors are the stored ones from the picture to the screen, as in the game.
//
// **Places.** A shader never sees a far place. What it draws comes in as the way from the eye (the model-view matrix is made in doubles), is turned to the world's axes by `toWorld`, and has the eye's own place from the globe's
// middle added, in the globe's radii: right to a few thousandths of a foot, and the same for every tile, so that nothing swims or shows a seam.
//
// **Two passes in one drawing.** The far one has a projection without an end and its near plane at `farNear`; at 0 a thing is drawn by the camera's own.
//
// Otherwise than the game: its haze is laid over the finished picture by reading the depth back. Here each thing has the same haze worked out at its own corners, and the sky at each pixel; but the globe the eye is near has it by the depth, as the game does, where the far things have a target of their own (air-look.ts). Its sea sees the ground through a copy of
// the picture; here it lets the ground through by the depth of the water, which comes with it. Left out, as Preview has none: clouds and weather, plants, snow, shadows, city lights.
import * as THREE from 'three';

/** One globe, as every shader of it reads it. */
export interface GlobeUniforms {
  /** From the eye's axes to the world's. */
  readonly toWorld: THREE.IUniform<THREE.Matrix3>;
  /** The eye from the globe's middle, in its radii, on the world's axes. */
  readonly eye: THREE.IUniform<THREE.Vector3>;
  /** Feet. */
  readonly radius: THREE.IUniform<number>;
  /** The shell of air, in radii. */
  readonly top: THREE.IUniform<number>;
  /** How thick the air is to the light, 0 for none (RenderAtmScatter's density). */
  readonly density: THREE.IUniform<number>;
  readonly air: THREE.IUniform<THREE.Vector3>;
  readonly sunWay: THREE.IUniform<THREE.Vector3>;
  readonly sunColor: THREE.IUniform<THREE.Vector3>;
  readonly starlight: THREE.IUniform<number>;
  /** How much of the day's light the air spreads: 1 at the ground, 0 from its top on. */
  readonly spread: THREE.IUniform<number>;
  /** The game's fog, a foot; and its color. */
  readonly fog: THREE.IUniform<number>;
  readonly fogColor: THREE.IUniform<THREE.Vector3>;
  /** In the view from above the sea is open round the eye while the one looked down on is under it: the cosine of the hole's edge, 2 for none. */
  readonly hole: THREE.IUniform<number>;
  /**
   * How far its look is that of a globe seen from space, 0 to 1. Out of the air the game draws no water and no near ground but one globe with a picture of its own (daworldglobe.cpp RenderNearGlobe, CreatePlanetTexture): the sea by its depth, dark but for the
   * shallows, the land without rock on slopes, dry places and patches. Here the ground's shader draws both, sea and land, and the sea's own surface fades away over it. The game changes at once at the air's top.
   */
  readonly afar: THREE.IUniform<number>;
  /** The air's color laid over it from out there (RenderFarFade, DrawFarTint). */
  readonly veil: THREE.IUniform<number>;
}

export const globeUniforms = (): GlobeUniforms => ({
  toWorld: { value: new THREE.Matrix3() },
  eye: { value: new THREE.Vector3(0, 0, 2) },
  radius: { value: 1 },
  top: { value: 1 },
  density: { value: 0 },
  air: { value: new THREE.Vector3(1, 1, 1) },
  sunWay: { value: new THREE.Vector3(0, 0, 1) },
  sunColor: { value: new THREE.Vector3(1, 1, 1) },
  starlight: { value: 0 },
  spread: { value: 0 },
  fog: { value: 0 },
  fogColor: { value: new THREE.Vector3() },
  hole: { value: 2 },
  afar: { value: 0 },
  veil: { value: 0 },
});

/** Every shader of a globe has it: the uniforms above and the haze. ground-look.ts has it too. */
export const COMMON = `
uniform mat3 toWorld;
uniform vec3 eye;
uniform float radius;
uniform float top;
uniform float density;
uniform vec3 air;
uniform vec3 sunWay;
uniform vec3 sunColor;
uniform float starlight;
uniform float spread;
uniform float fog;
uniform vec3 fogColor;
uniform float hole;
uniform float afar;
uniform float veil;

/** Where a ray enters and leaves a ball about the middle. */
vec2 sphereHit( vec3 o, vec3 d, float r ) {
	float along = - dot( o, d );
	vec3 closest = o + d * along;
	float h = r * r - dot( closest, closest );
	if ( h < 0.0 ) return vec2( 0.0, - 1.0 );
	h = sqrt( h );
	return vec2( along - h, along + h );
}

/** AtmScatter.f.glsl: the light the air throws toward the eye along \`ray\` as far as \`end\`, and in the fourth how much it hides. */
vec4 haze( vec3 ray, float end ) {
	if ( density <= 0.0 ) return vec4( 0.0 );
	vec2 shell = sphereHit( eye, ray, top );
	float t0 = max( shell.x, 0.0 );
	float t1 = min( shell.y, end );
	if ( t1 <= t0 ) return vec4( 0.0 );
	float thick = top - 1.0;
	vec3 tint = max( air, vec3( 0.04 ) );
	tint /= max( max( tint.r, tint.g ), tint.b );
	vec3 extinction = tint * tint * 1.9 + vec3( 0.12 );
	const int STEPS = 12;
	float ds = ( t1 - t0 ) / float( STEPS );
	float optical = 0.0;
	vec3 glow = vec3( 0.0 );
	vec3 forward = vec3( 0.0 );
	for ( int i = 0; i < STEPS; i ++ ) {
		vec3 P = eye + ray * ( t0 + ds * ( float( i ) + 0.5 ) );
		float r = length( P );
		float h = clamp( ( r - 1.0 ) / thick, 0.0, 1.0 );
		float part = exp( - h * 5.0 ) * density * ds / thick;
		optical += part;
		float cosSun = dot( P / r, sunWay );
		float lit = smoothstep( - 0.14, 0.06, cosSun + h * 0.12 );
		float sunPath = exp( - h * 5.0 ) * 0.42 / max( cosSun * 0.92 + 0.16, 0.045 ) - 0.22 * smoothstep( 0.2, 0.7, cosSun );
		vec3 reach = exp( - extinction * sunPath - vec3( optical * 0.35 ) );
		glow += reach * lit * part * ( tint * ( 0.8 + 0.2 * smoothstep( 0.0, 0.3, cosSun ) ) + vec3( 0.2 ) * ( 1.0 - smoothstep( 0.0, 0.35, cosSun ) ) );
		forward += reach * lit * part;
		glow += tint * ( 1.0 - lit ) * part * 0.1 * exp( - optical * 0.2 );
	}
	float mu = dot( ray, sunWay );
	float g = 0.78;
	float mie = ( 1.0 - g * g ) / pow( max( 1.0 + g * g - 2.0 * g * mu, 1e-3 ), 1.5 ) * 0.08;
	vec3 color = sunColor * ( glow * 0.75 * ( 1.0 + mu * mu ) * 0.8 + forward * mie * 0.5 );
	return vec4( 1.0 - exp( - color * 1.25 ), 1.0 - exp( - optical * 0.85 ) );
}
`;

/** For what has corners: its place on the screen, its place from the middle, and the haze and fog before it. */
export const CORNER = `${COMMON}
uniform float farNear;
varying vec3 vFrom;
varying vec4 vHaze;
varying float vFog;
/** From the eye, feet, on the world's axes. */
varying vec3 vAway;
void corner( vec3 p ) {
	vec4 v = modelViewMatrix * vec4( p, 1.0 );
	gl_Position = projectionMatrix * v;
	// 1 - 2 near / distance: nothing is too far, and near and far in a depth of 24 bits as well as they go.
	if ( farNear > 0.0 ) gl_Position.z = gl_Position.w - 2.0 * farNear;
	vAway = toWorld * v.xyz;
	vFrom = eye + vAway / radius;
	float far = length( vAway );
	vHaze = haze( vAway / max( far, 1e-3 ), far / radius );
	float d = max( - v.z, 0.0 ) * fog;
	vFog = 1.0 - clamp( exp( - d * d ), 0.0, 1.0 );
}
`;

export const NOISE = `
/** A number for each corner of a cube of whole numbers, and between them smoothly. All eight are worked out side by side: corner by corner it is the same number, but the driver took twice as long to build the ground's shader, which has some twenty of these. */
float noise3( vec3 q ) {
	vec3 i = floor( q );
	vec3 f = fract( q );
	f = f * f * ( 3.0 - 2.0 * f );
	vec3 a = fract( i * 0.3183099 + 0.1 ) * 17.0;
	vec3 b = fract( ( i + 1.0 ) * 0.3183099 + 0.1 ) * 17.0;
	vec4 x = vec4( a.x, b.x, a.x, b.x );
	vec4 y = vec4( a.y, a.y, b.y, b.y );
	vec4 lower = fract( x * y * a.z * ( x + y + a.z ) );
	vec4 upper = fract( x * y * b.z * ( x + y + b.z ) );
	vec4 alongY = mix( vec4( lower.xz, upper.xz ), vec4( lower.yw, upper.yw ), f.x );
	vec2 alongZ = mix( alongY.xz, alongY.yw, f.y );
	return mix( alongZ.x, alongZ.y, f.z );
}
/** H_Dither.glsl: without it a dark sky falls into bands. */
vec3 dither() {
	return vec3( ( fract( 52.9829189 * fract( dot( gl_FragCoord.xy, vec2( 0.06711056, 0.00583715 ) ) ) ) * 2.0 - 1.0 ) / 255.0 );
}
`;

export const FRAGMENT_TOP = `${COMMON}${NOISE}
varying vec3 vFrom;
varying vec4 vHaze;
varying float vFog;
varying vec3 vAway;
`;

/** The layers of a ground's picture: the five of `PreviewWorld.globes[].pictures`, and the grass. */
export const GROUND_LAYERS = 6;

const GROUND_VERTEX = `${CORNER}
attribute float lies;
varying vec3 vNormalW;
varying vec2 vAt;
varying float vLies;
void main() {
	corner( position );
	vNormalW = normal;
	vAt = uv;
	vLies = lies;
}`;

const GROUND_FRAGMENT = `${FRAGMENT_TOP}
precision highp sampler2DArray;
uniform sampler2DArray pictures;
uniform float grass;
varying vec3 vNormalW;
varying vec2 vAt;
varying float vLies;

const float PICTURE_FT = 7.33;
vec3 variant( vec2 at, vec2 dx, vec2 dy, float i, float layer ) {
	float r = floor( fract( sin( i * 12.9898 ) * 43758.5453 ) * 4.0 );
	mat2 m = r < 1.0 ? mat2( 1.0, 0.0, 0.0, 1.0 ) : r < 2.0 ? mat2( 0.0, 1.0, - 1.0, 0.0 ) : r < 3.0 ? mat2( - 1.0, 0.0, 0.0, - 1.0 ) : mat2( 0.0, - 1.0, 1.0, 0.0 );
	return textureGrad( pictures, vec3( m * at + sin( vec2( 3.0, 7.0 ) * i ), layer ), m * dx, m * dy ).rgb;
}
/**
 * terSample: a picture laid in patches, each turned and shifted, so that its repeating doesn't show. The patches go by the place on the globe and the turns are by quarters: \`uv\` is counted anew in each tile, by whole numbers of 900
 * pictures (rust: world.rs), and only so do both run on from tile to tile. For the same reason \`div\` goes into 900.
 */
vec3 laid( float layer, float div, vec2 dx, vec2 dy ) {
	vec2 at = vAt / div;
	float l = noise3( vFrom * ( radius / ( PICTURE_FT * div ) * ( div > 100.0 ? 1.4 : div > 10.0 ? 0.9 : 0.45 ) ) + div * 0.013 ) * 8.0;
	float i = floor( l );
	vec3 a = variant( at, dx / div, dy / div, i, layer );
	vec3 b = variant( at, dx / div, dy / div, i + 1.0, layer );
	return mix( a, b, smoothstep( 0.2, 0.8, l - i - 0.1 * dot( a - b, vec3( 1.0 ) ) ) );
}
/** terScales: the picture at 7, 206 and 6,180 ft. The smallest is let go where it has shrunk to its mean. */
vec3 ground( float layer, vec2 dx, vec2 dy, float close ) {
	vec3 c = mix( laid( layer, 30.0, dx, dy ), laid( layer, 900.0, dx, dy ), 0.5 );
	return close > 0.0 ? mix( c, laid( layer, 1.0, dx, dy ), 0.5 ) : mix( c, textureLod( pictures, vec3( 0.5, 0.5, layer ), 12.0 ).rgb, 0.5 );
}

void main() {
	vec2 dx = dFdx( vAt );
	vec2 dy = dFdy( vAt );
	float shrunk = max( length( dx ), length( dy ) );
	float close = shrunk < 1.5 ? 1.0 : 0.0;
	vec3 P = vFrom * radius;
	vec3 up = normalize( vFrom );
	vec3 N = normalize( vNormalW );

	// The kinds of ground by height, with a ragged edge between two.
	float rough = noise3( P / 41.0 ) * 0.5 + noise3( P / 280.0 ) * 0.5;
	float l = clamp( vLies + ( rough - 0.5 ) * 0.5, 0.0, 4.0 );
	float i = min( floor( l ), 3.0 );
	float f = smoothstep( 0.35, 0.65, l - i );
	vec3 c = vec3( 0.0 );
	if ( f < 1.0 ) c += ground( i, dx, dy, close ) * ( 1.0 - f );
	if ( f > 0.0 ) c += ground( i + 1.0, dx, dy, close ) * f;
	c *= mix( 0.86, 1.14, noise3( P / 2990.0 ) );

	// landMacro: patches of 420 to 5,200 ft, and with them where grass grows.
	float wide = noise3( P / 5200.0 );
	float mid = noise3( P / 1500.0 + 9.0 );
	float small = noise3( P / 420.0 + 4.0 );
	if ( grass > 0.0 ) {
		float grows = smoothstep( 0.08, 0.22, wide * 0.5 + mid * 0.3 + small * 0.1 - 0.22 + rough * 0.1 ) * smoothstep( 0.6, 1.1, l ) * ( 1.0 - smoothstep( 3.0, 3.4, l ) );
		if ( grows > 0.0 ) {
			// TerrainLitFlora, whose largest is 510 pictures wide.
			vec3 g = mix( mix( laid( 5.0, 300.0, dx, dy ), laid( 5.0, 30.0, dx, dy ), 0.5 ), laid( 5.0, 30.0 / 17.0, dx, dy ), 0.5 );
			c = mix( c, g, grows );
		}
	}
	float green = clamp( ( c.g - c.r ) * 9.0 + 0.15, 0.0, 1.0 );
	c *= 0.86 + 0.28 * ( wide * 0.5 + mid * 0.35 + small * 0.15 );
	c = mix( c, c * mix( vec3( 0.82, 1.02, 0.92 ), vec3( 1.26, 1.02, 0.62 ), smoothstep( 0.42, 0.68, wide + ( mid - 0.5 ) * 0.45 ) ), green * 0.8 );

	// computeLighting (TerrainLitFlora.f.glsl): the day's light the air spreads and the stars', by how far the ground turns up, and the sun.
	float sunUp = dot( sunWay, up );
	float ambient = mix( starlight, ( starlight + max( sunUp, 0.0 ) ) * 0.5, spread );
	vec3 light = vec3( mix( ambient * 0.15, ambient, ( dot( N, up ) + 1.0 ) / 2.0 ) ) + sunColor * max( dot( N, sunWay ), 0.0 ) * max( sunUp, 0.0 );
	c *= clamp( light, 0.0, 1.0 );
	c = mix( c, fogColor, vFog );
	c = c * ( 1.0 - vHaze.a ) + vHaze.rgb;
	gl_FragColor = vec4( c + dither(), 1.0 );
}`;

/**
 * Heights near the sea's level, as they go from a tile's corners to its pixels. On both sides of a coast the ground goes as the square of the way from it (rust: land.rs `altitude`, `relief`), so along a straight line between two corners the coast lay
 * close to one of them, a tooth in each cell. Their roots go straight. The same for the ground and the sea, and for every tile, or they wouldn't meet.
 */
export const BENT = `
const float SEA_BEND = 1.0;
float bent( float high ) {
	return high < 0.0 ? - SEA_BEND * sqrt( - high ) : sqrt( high );
}
float unbent( float root ) {
	return root < 0.0 ? - root * root / ( SEA_BEND * SEA_BEND ) : root * root;
}
`;

const SEA_VERTEX = `${CORNER}${BENT}
attribute float deep;
varying float vRoot;
void main() {
	corner( position );
	// The ground's own faces are straight between their corners, and stand up to a foot out of water that is there: the sea counts as a little nearer.
	if ( farNear > 0.0 ) gl_Position.z = gl_Position.w - 2.0 * farNear * 1.006;
	vRoot = bent( - deep );
}`;

/** The wind that ruffles the sea, 0 to 1: some 12 miles an hour. Preview has no weather. */
const WIND = 0.3;
/** DrawSea's five waves: how high, and turned how far from the wind (OpenShoresMain@063e763 src/lib/graphics/auvolclouds.cpp:2699-2701). */
const AMPS = [0, 0.1 * WIND, 0.07 * (0.4 + WIND), 0.05 * (0.5 + WIND), 0.03 * (0.6 + WIND)];
const TURNS = [0, 0.38, -0.52, 0.85, -1.1];
/** How fast the ripples drift, in ft/s (:2694). */
export const SEA_FLOW_FT_S = 1.2 + 9 * WIND;
const floats = (a: readonly number[]): string => a.map((x) => x.toFixed(4)).join(', ');

/** A habitable world's first sea (daworldglobe.cpp GetSeaColor, GetSeaTint), for a world that doesn't say (PreviewGroundLook.sea). */
export const SEA_TINT = Object.freeze([0.0828, 0.2276, 0.4966, 0.85] as const);

/** What the sea's bright grains come to where a pixel is wider than they are: the mean of `sparkle`. */
const SPARKLE_MEAN = 0.16;

const SEA_FRAGMENT = `${FRAGMENT_TOP}${BENT}
uniform sampler2D water;
uniform sampler2D ripples;
/** Seconds; the wind's way, level where the eye is; the eye from where the waves are counted, feet. */
uniform float time;
uniform vec3 wind;
uniform vec3 fromWaves;
uniform vec3 flow;
uniform float gravity;
uniform float under;
/** The sea's picture on the whole. */
uniform vec3 waterMean;
varying float vRoot;
/** What the sea's picture is turned to, and how far. */
uniform vec4 seaTint;

vec3 recolor( vec3 c ) {
	return mix( c, seaTint.rgb * ( dot( c, vec3( 0.299, 0.587, 0.114 ) ) / 0.27 ), seaTint.a );
}
/** A noise by the shader has no smaller copies to be read from afar: what is finer than a pixel goes to its mean instead. \`wide\`: how many of its cells there are in a pixel. */
float soft3( vec3 q, float wide ) {
	return wide < 1.0 ? mix( noise3( q ), 0.5, smoothstep( 0.3, 1.0, wide ) ) : 0.5;
}
float layered( vec3 q, float wide ) {
	return soft3( q, wide ) * 0.55 + soft3( q * 2.03 + 3.1, wide * 2.03 ) * 0.3 + soft3( q * 4.1 + 7.7, wide * 4.1 ) * 0.15;
}
/** smoothstep, never narrower than a pixel. */
float step3( float a, float b, float x ) {
	float w = fwidth( x ) * 0.7;
	return smoothstep( a - w, b + w, x );
}
vec4 planes( sampler2D s, vec3 q, vec3 w ) {
	return texture2D( s, q.yz ) * w.x + texture2D( s, q.xz ) * w.y + texture2D( s, q.xy ) * w.z;
}
vec3 waveNormal( vec3 P, vec3 up, vec3 w, float far, float px ) {
	const float lengths[ 5 ] = float[ 5 ]( 96.0, 53.0, 29.0, 15.0, 7.0 );
	const float amps[ 5 ] = float[ 5 ]( ${floats(AMPS)} );
	const float turns[ 5 ] = float[ 5 ]( ${floats(TURNS)} );
	vec3 side = cross( up, wind );
	vec3 rel = fromWaves + vAway;
	vec3 grad = vec3( 0.0 );
	for ( int i = 1; i < 5; i ++ ) {
		vec3 way = wind * cos( turns[ i ] ) + side * sin( turns[ i ] );
		float k = 6.2831853 / lengths[ i ];
		float along = dot( rel, way );
		float fade = 1.0 - smoothstep( 0.35, 1.4, fwidth( along ) * k );
		if ( fade > 0.0 ) grad += ( way - up * dot( way, up ) ) * cos( along * k - time * sqrt( gravity * k ) ) * amps[ i ] * fade * k;
	}
	vec3 t = normalize( cross( abs( up.z ) < 0.9 ? vec3( 0.0, 0.0, 1.0 ) : vec3( 1.0, 0.0, 0.0 ), up ) );
	vec3 b = cross( up, t );
	// Farther off than the game ever draws this sea, the largest ripples would be streaks as long as a bay.
	vec2 d = ( planes( ripples, ( P - flow ) / 190.0, w ).rg - 0.5 ) * 0.16 * ( 1.0 - smoothstep( 6.0, 24.0, px ) );
	d += ( planes( ripples, P.yzx * vec3( 1.0, - 1.0, 1.0 ) / 61.0 - flow.yzx * vec3( 1.0, - 1.0, 1.0 ) / 44.0, w ).rg - 0.5 ) * 0.1 * ( 1.0 - smoothstep( 600.0, 5000.0, far ) );
	d += ( planes( ripples, P.zxy / 17.0 - flow.zxy / 9.0, w ).rg - 0.5 ) * 0.09 * ( 1.0 - smoothstep( 120.0, 900.0, far ) );
	return normalize( up - grad + t * d.x + b * d.y );
}

void main() {
	// How many feet a pixel is wide.
	float px = max( length( dFdx( vAway ) ), length( dFdy( vAway ) ) );
	if ( vRoot >= 0.0 ) discard;
	float vDeep = - unbent( vRoot );
	vec3 up = normalize( vFrom );
	// The hole fades in from its edge, and is open from half of it on (Water.f.glsl:141-160).
	float closed = 1.0;
	if ( hole < 1.0 ) {
		float in_ = 2.0 * ( dot( up, normalize( eye ) ) - hole ) / ( 1.0 - hole );
		if ( in_ >= 1.0 ) discard;
		closed = cos( max( in_, 0.0 ) * 1.5707963 );
	}
	vec3 P = vFrom * radius;
	float far = length( vAway );
	vec3 V = - vAway / max( far, 1e-3 );
	vec3 w = pow( abs( up ), vec3( 6.0 ) );
	w /= w.x + w.y + w.z;

	float sunUp = max( dot( sunWay, up ), 0.0 );
	float day = min( starlight + sunUp, 1.0 );
	vec3 light = clamp( sunColor * sunUp, 0.0, 1.0 ) + vec3( day * 0.8 );
	// The weights are turned with the axes. In the game they aren't, and so its large picture is drawn out into long streaks wherever one of the axes stands nearly upright.
	vec3 base = mix( planes( water, P / 420.0, w ).rgb, planes( water, P.zxy / 1370.0 + 0.37, w.zxy ).rgb, smoothstep( 0.3, 0.7, noise3( P / 900.0 ) ) );
	base = mix( base, waterMean, smoothstep( 8.0, 40.0, px ) ) * 0.5;
	base = recolor( base * ( 0.92 + 0.16 * noise3( P / 260.0 ) ) );
	vec3 body = base * light;

	if ( under > 0.5 ) {
		gl_FragColor = vec4( mix( min( body, 1.0 ), fogColor, vFog ), 1.0 ) * 0.95 * closed;
		return;
	}
	float upness = max( dot( up, V ), 0.05 );
	float path = vDeep / upness;
	float detail = 1.0 - smoothstep( 900.0, 3500.0, far );
	vec3 n = waveNormal( P, up, w, far, px );
	vec3 R = reflect( - V, n );

	float r = max( dot( R, sunWay ), 0.0 );
	float rise = smoothstep( 0.0, 0.08, dot( sunWay, up ) );
	// Its grains are a foot wide: nearer than that to a pixel they are there, and farther off their mean is. The sun's disk goes soft with the waves that are finer than a pixel.
	float grains = 1.0 - smoothstep( 0.25, 0.9, px );
	float sparkle = ${SPARKLE_MEAN};
	if ( grains > 0.0 ) sparkle = mix( sparkle, step3( 0.53, 0.74, noise3( ( P - flow ) * 0.9 ) * 0.5 + noise3( ( P.yzx - flow.yzx ) * 1.27 + ( P.zxy - flow.zxy ) * 0.6 ) * 0.5 ), grains );
	float disk = mix( step3( 0.9945, 0.998, r ), pow( r, 260.0 ), 0.5 + 0.5 * smoothstep( 0.8, 5.0, px ) );
	float ringOf = mix( pow( r, 24.0 ) * 0.5, smoothstep( 0.93, 0.965, r ), grains );
	vec3 spec = sunColor * ( disk * 1.1 + ringOf * 0.6 * sparkle + pow( r, 90.0 ) * 0.07 ) * rise;
	vec3 glow = sunColor * ( pow( r, 9.0 ) * 0.34 + pow( max( dot( - V + up * dot( V, up ) * 2.0, sunWay ), 0.0 ), 6.0 ) * 0.2 ) * rise;

	vec3 tint = clamp( base / max( max( base.r, max( base.g, base.b ) ), 0.001 ), vec3( 0.05 ), vec3( 1.0 ) );
	float murk = ( 1.0 - exp( - path / 26.0 ) ) * 4.0;
	float band = ( floor( murk ) + smoothstep( 0.38, 0.62, fract( murk ) ) ) / 4.0;
	vec3 tone = mix( min( base * 2.1 + tint * 0.06, vec3( 1.0 ) ) * light, body * 0.82, band );
	float through = ( 1.0 - band ) * ( 1.0 - band ) * 0.8 * detail;

	float fresnel = 0.02 + 0.98 * pow( 1.0 - clamp( dot( n, V ), 0.0, 1.0 ), 5.0 );
	fresnel = mix( fresnel, max( fresnel, 0.62 ), smoothstep( 400.0, 7000.0, far ) * pow( 1.0 - upness, 3.0 ) );
	vec3 horizon = min( mix( air, vec3( 1.0 ), 0.2 ) * day, vec3( 0.9 ) );
	if ( fog > 0.0 ) horizon = mix( horizon, fogColor, 0.5 );
	vec3 mirrored = normalize( R + up * max( - dot( R, up ), 0.0 ) * 1.05 );
	vec3 refl = mix( horizon, air * day, sqrt( max( dot( mirrored, up ), 0.0 ) ) ) + glow;

	// What shows through is left to what is there already: the color is laid down with its share taken in.
	float cover = 1.0 - through * ( 1.0 - fresnel );
	vec3 c = mix( mix( body, tone, detail ) * ( 1.0 - through ), refl, fresnel ) + spec;

	// The wind darkens the sea in patches.
	c *= 1.0 - ${(0.14 * WIND).toFixed(4)} * smoothstep( 0.52, 0.68, layered( ( P - flow * 1.6 ) * 0.011, px * 0.011 ) );

	// Foam along the shore.
	float shore = 1.0 - smoothstep( 450.0, 1500.0, far );
	if ( shore > 0.0 && vDeep < 15.0 ) {
		float lace = layered( ( P - flow ) * 0.11, px * 0.11 );
		float fine = layered( ( P - flow * 1.4 ) * 0.37, px * 0.37 );
		float edge = 1.0 - smoothstep( 0.0, 5.0 * ( 0.55 + 0.9 * lace ) * ${(1 + WIND * 0.8).toFixed(2)}, vDeep );
		float swash = sin( vDeep * 0.55 - time * 0.5 + lace * 5.0 ) * 0.5 + 0.5;
		float reach = edge * edge * ( 0.6 + 0.4 * swash ) * shore * 1.35 - fine * 0.9;
		// Where a pixel holds many of its shapes, as much foam as they have on the whole: how far the threshold is spread.
		float spread = fwidth( reach ) * 0.7 + 0.25 * smoothstep( 0.3, 1.5, px * 0.37 );
		float foam = smoothstep( - 0.05 - spread, 0.25 + spread, reach ) * mix( 0.3, 1.0, smoothstep( 0.36, 0.62, layered( ( P - flow * 1.2 ) * 0.55 + 5.0, px * 0.55 ) ) );
		float ring = fract( vDeep / 5.5 - time * 0.07 + lace * 0.9 );
		ring = smoothstep( 0.0, 0.05, ring ) * ( 1.0 - smoothstep( 0.09, 0.14, ring ) ) * ( 1.0 - smoothstep( 3.0, 15.0, vDeep ) ) * smoothstep( 0.3, 0.55, fine );
		foam = clamp( max( foam * 0.9, ring * 0.6 * shore ) * smoothstep( 0.02, 0.3, vDeep ), 0.0, 0.8 );
		c = mix( c, mix( vec3( 0.85 ), tint, 0.15 ) * light / max( 1.0, max( light.r, max( light.g, light.b ) ) ), foam );
		cover = mix( cover, 1.0, foam );
	}
	c = mix( c, horizon + glow * 0.7, smoothstep( 1500.0, 16000.0, far ) * pow( 1.0 - upness, 6.0 ) * 0.85 );
	c = min( c, vec3( 1.0 ) );
	c = mix( c, fogColor * cover, vFog );
	c = c * ( 1.0 - vHaze.a ) + vHaze.rgb * cover;
	// The water's edge fades in, from afar over more of it.
	float edge = smoothstep( 0.0, mix( 30.0, 0.3, detail ), path );
	gl_FragColor = vec4( c + dither(), cover ) * edge * closed * ( 1.0 - afar );
}`;

const AIR_VERTEX = `
uniform mat3 toWorld;
varying vec3 vRay;
void main() {
	vec4 v = modelViewMatrix * vec4( position, 1.0 );
	vRay = toWorld * v.xyz;
	gl_Position = projectionMatrix * v;
	gl_Position.z = 0.0; // drawn before all that stands before it
}`;

/** The sky of one globe: its haze where no ground is, and from within the shell of air over all of it (Atmosphere.v.glsl), which fades out toward its top. */
const AIR_FRAGMENT = `${COMMON}${NOISE}
/** The air's density over 100 times .6, and how full the shell is where the eye is. */
uniform float shell;
uniform float full;
varying vec3 vRay;
void main() {
	vec3 ray = normalize( vRay );
	vec2 out_ = sphereHit( eye, ray, top );
	if ( out_.y <= 0.0 ) discard;
	vec4 h = haze( ray, 1e9 );
	// The game draws the shell and then lays the haze over it (RenderAtmosphere, then RenderAtmScatter: OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:3073-3079).
	if ( spread > 0.0 ) {
		float sun = max( dot( normalize( eye + ray * out_.y ), sunWay ), 0.0 );
		h.rgb += min( air * sunColor * sun, 1.0 ) * min( shell * sun + full, 1.0 ) * spread * ( 1.0 - h.a );
	}
	gl_FragColor = vec4( h.rgb + dither(), h.a );
}`;

const over = { blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor } as const;
const plain = (o: THREE.ShaderMaterialParameters): THREE.ShaderMaterial => new THREE.ShaderMaterial({ toneMapped: false, forceSinglePass: true, ...o });
type Shared = Readonly<Record<string, THREE.IUniform>>;

/** `farNear`: 0 for what is drawn among the ship. */
export const groundMaterial = (globe: GlobeUniforms, own: Shared, farNear: THREE.IUniform<number>): THREE.ShaderMaterial =>
  plain({ vertexShader: GROUND_VERTEX, fragmentShader: GROUND_FRAGMENT, uniforms: { ...globe, ...own, farNear } });

/** Ground whose picture is there already, from the far things' own: it writes how near it is and nothing else, so that a hill hides the ship behind it. */
export const depthMaterial = (): THREE.ShaderMaterial =>
  plain({ vertexShader: 'void main() {\n\tgl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );\n}', fragmentShader: 'void main() {\n\tgl_FragColor = vec4( 0.0 );\n}', side: THREE.DoubleSide, colorWrite: false });

/** Seen from below too. Among the ship it comes after all that is solid, as it lets through; in the far pass it goes in its place among the rest. */
export const seaMaterial = (globe: GlobeUniforms, own: Shared, farNear: THREE.IUniform<number>, amongShip: boolean): THREE.ShaderMaterial =>
  plain({
    vertexShader: SEA_VERTEX, fragmentShader: SEA_FRAGMENT, uniforms: { ...globe, ...own, farNear }, side: THREE.DoubleSide, transparent: amongShip, depthWrite: true, ...over,
    // Over ground a hand's breadth below it.
    polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -2,
  });

export const airMaterial = (globe: GlobeUniforms, own: Shared): THREE.ShaderMaterial =>
  plain({ vertexShader: AIR_VERTEX, fragmentShader: AIR_FRAGMENT, uniforms: { ...globe, ...own }, side: THREE.BackSide, depthTest: false, depthWrite: false, ...over });
