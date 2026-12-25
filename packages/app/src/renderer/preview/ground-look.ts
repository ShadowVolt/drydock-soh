// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// The ground of a world that is `planet`, colored the game's way (OpenShoresMain@063e763 src/lib/graphics/resources/shaders: H_TerrainLook, H_Land, TerrainLitFlora) by what the core says of it (PreviewGroundLook) and of each corner. P3's; what is
// shared is in core-rs/rust/src/preview/PLANET.md. The places, the haze and the fog are flying-look.ts's `CORNER` and `COMMON`, as for the sea and the air.
//
// **Otherwise than the game, and why**
// - Our UV is counted anew in each tile, by whole numbers of 900 pictures. So a picture is laid only at sizes that go into 900, and is turned only by angles that keep whole numbers whole: twelve of them (quarters, and those of the triangle
//   3, 4, 5 between) where the game takes any, and quarters alone for what goes into 900 once or twice. 6.4 stands for its 6.37, 450 for 510, 180 for 163.8. What it takes from flat noise by UV is taken by the place on the globe, at the same size in feet.
// - No tables: the heights come in feet, and the bands are compared with them.
// - A second picture of two that are mixed isn't read where its share is nothing, nor a picture so far off that all of it falls into a pixel or two: that is its mean.
// - From space (`afar`) the game draws a globe with one picture of 4,096 x 2,048 it has baked with GlobeFlora. Here the same terms are worked out at each pixel of the tiles there are: finer, nothing to bake or keep, and no jump at the air's top.
//   Between, the two looks are mixed. A globe without air keeps its near look.
// - Left out: pavement, minerals, city light, wetness and shadows, as Preview has none of them. The grass is the library's; the game paints it from the plants of the world.
import * as THREE from 'three';
import type { PreviewWorld } from '@drydock-soh/core-rs';
import * as api from '@drydock-soh/core/api';
import type { LibraryTextureAnswer } from '../../shared/library-texture';
import { FEET_PER_METER } from '../core-root';
import { pixelTexture, type FetchPicture } from '../view/game-pictures';
import { BENT, CORNER, FRAGMENT_TOP, SEA_TINT, type GlobeUniforms } from './flying-look';
import type { PlanetLevel } from './planet-level';
import { ownTurn } from './own-turn';

/** The layers of its picture: the five of `PreviewGroundLook.pictures`, then these. All are in the texture library. */
export const OVER_GROUND = ['Grass.png', 'SnowModerate.png'] as const;
/** What makes the bands' edges rough (texNoise). It is bundled: the game's pictures have it (FetchPicture), for the shield's bubble. */
export const ROUGHNESS = 'TerNoise.png';

export interface GroundDeps {
  /** DocumentHost.libraryTexture. */
  library(id: number, maxSize: number): Promise<LibraryTextureAnswer>;
  readonly picture: FetchPicture;
  /** The world is gone: what comes now is let go. */
  over(): boolean;
}

/** One globe's ground. */
export interface GroundOf {
  /** By [far, near]: with the far things, and once more among the ship (flying.ts). */
  readonly materials: readonly [THREE.ShaderMaterial, THREE.ShaderMaterial];
  /** Bumps and the finest grain at `full`; neither at `medium` or `simple`. Another level compiles nothing anew while one flies: it is a uniform. */
  level(l: PlanetLevel): void;
  /** Materials and pictures. It must not throw. */
  dispose(): void;
}

// `corner` is the attribute's name and that of CORNER's function: here the function has another.
const VERTEX = `#define corner placeCorner
${CORNER}
#undef corner
${BENT}
/** 1 for a globe with a sea. */
uniform float level;
attribute vec3 corner;
varying vec3 vNormalW;
varying vec2 vAt;
varying vec3 vCorner;
void main() {
	placeCorner( position );
	vNormalW = normal;
	// From space the sea is this ground: its floor lies at the sea's level then.
	if ( afar > 0.0 && corner.x < 0.0 && level > 0.5 ) {
		vec3 up = normalize( vFrom );
		placeCorner( position - up * corner.x * afar );
		vNormalW = normalize( mix( normal, up, afar ) );
	}
	vAt = uv;
	vCorner = vec3( bent( corner.x ), corner.yz );
}`;

const FRAGMENT = `${FRAGMENT_TOP}${BENT}
precision highp sampler2DArray;
uniform sampler2DArray pictures;
uniform sampler2D roughness;
/** From the world's axes to the globe's own: the cube its tiles are cut from. */
uniform mat3 toOwn;
/** How wide a picture is laid, feet: 1 / terLook.y. */
uniform float pictureFt;
/** terMean, and those of the grass and the snow; terPalette; terLook.x; terDry. */
uniform vec3 means[ 7 ];
uniform vec3 palette[ 5 ];
uniform float strength;
uniform float dryness;
/** The feet up to which the coast, the lowland and the midland go; the globe's highest, 1 for one without frost. */
uniform vec3 bands;
uniform float peak;
uniform float hasSea;
/** terSeaShallow, terSeaDeep, terSea.w; 0 ft where there are no shallows. */
uniform vec3 shallowColor;
uniform vec3 deepColor;
uniform float shoalFt;
/** What the water does to the color of what is seen through it (WaterPlus.f.glsl, seen); nothing for an eye under water. */
uniform vec3 throughWater;
/** The sea's picture as the game turns it for a globe seen from space, on the whole (GetTerrainLook, farView). */
uniform vec3 seaAfar;
/** It has air: H_Land counts there alone (landA, dasolarsystem.cpp:2625-2696). */
uniform float airy;
/** 1 with bumps and the finest grain. */
uniform float full;
varying vec3 vNormalW;
varying vec2 vAt;
/** Feet over the sea's level, bent; growth, snow. */
varying vec3 vCorner;

const int GRASS = 5;
const int SNOW = 6;

float luma( vec3 c ) {
	return dot( c, vec3( 0.299, 0.587, 0.114 ) );
}
float unevenness( vec2 at ) {
	return dot( texture( roughness, at ).rgb, vec3( 1.0 / 3.0 ) );
}

/** A way over the ground a picture is laid by: its UV, how that goes from pixel to pixel, and how many pictures there are in a pixel. */
struct Way {
	vec2 at;
	vec2 dx;
	vec2 dy;
	float shrunk;
};
Way way( vec2 at, vec2 dx, vec2 dy ) {
	return Way( at, dx, dy, max( length( dx ), length( dy ) ) );
}

/** A picture is laid in patches, each turned and shifted, so that its repeating doesn't show: the two that meet at a pixel, and how far it is from the one to the other. */
struct Patches {
	mat2 turnA;
	mat2 turnB;
	vec2 shiftA;
	vec2 shiftB;
	float f;
};
mat2 turnOf( float i, bool quarters ) {
	float r = fract( sin( i * 12.9898 ) * 43758.5453 ) * 4.0;
	float q = floor( r );
	vec2 t = q < 1.0 ? vec2( 1.0, 0.0 ) : q < 2.0 ? vec2( 0.0, 1.0 ) : q < 3.0 ? vec2( - 1.0, 0.0 ) : vec2( 0.0, - 1.0 );
	float k = quarters ? 0.0 : floor( ( r - q ) * 3.0 );
	if ( k > 0.0 ) {
		vec2 more = k < 2.0 ? vec2( 0.8, 0.6 ) : vec2( 0.6, 0.8 );
		t = vec2( t.x * more.x - t.y * more.y, t.y * more.x + t.x * more.y );
	}
	return mat2( t.x, t.y, - t.y, t.x );
}
/** \`wide\`: feet from patch to patch. */
Patches patchesOf( vec3 P, float wide, float salt, float many, float first, bool quarters ) {
	float l = noise3( P / wide + salt ) * many;
	float i = floor( l );
	return Patches( turnOf( i + first, quarters ), turnOf( i + 1.0 + first, quarters ), sin( vec2( 3.0, 7.0 ) * ( i + first ) ), sin( vec2( 3.0, 7.0 ) * ( i + 1.0 + first ) ), l - i );
}
vec3 laid( int layer, vec2 at, vec2 dx, vec2 dy, mat2 m, vec2 shift, bool turn ) {
	if ( ! turn ) return textureGrad( pictures, vec3( at + shift, float( layer ) ), dx, dy ).rgb;
	return textureGrad( pictures, vec3( m * at + shift, float( layer ) ), m * dx, m * dy ).rgb;
}
/** terSample, of a picture \`div\` times as large. Beyond .1 and .9 the other's share is nothing, or the two differ by more than any two places in these pictures do. */
vec3 sampleOf( int layer, Way w, float div, Patches p, bool turn ) {
	vec3 c = means[ layer ];
	if ( w.shrunk <= 4.0 * div ) {
		vec2 at = w.at / div;
		vec2 dx = w.dx / div;
		vec2 dy = w.dy / div;
		vec3 a = c;
		vec3 b = c;
		if ( p.f <= 0.9 ) a = laid( layer, at, dx, dy, p.turnA, p.shiftA, turn );
		if ( p.f >= 0.1 ) b = laid( layer, at, dx, dy, p.turnB, p.shiftB, turn );
		c = p.f < 0.1 ? a : p.f > 0.9 ? b : mix( a, b, smoothstep( 0.2, 0.8, p.f - 0.1 * dot( a - b, vec3( 1.0 ) ) ) );
	}
	return c;
}

/** One for each size, the same for all five pictures (terVarHave). */
Patches by1;
Patches by30;
Patches by900;
Patches byGrain;

/** terScales: at 7, 206 and 6,180 ft. */
vec3 scales( int layer, Way w, bool turn, out vec3 finest ) {
	finest = sampleOf( layer, w, 1.0, by1, turn );
	return mix( mix( sampleOf( layer, w, 30.0, by30, turn ), sampleOf( layer, w, 900.0, by900, turn ), 0.5 ), finest, 0.5 );
}
/** terTile: from above and from the two sides, by how the ground lies; and its grain. */
vec3 tile( int layer, Way above, Way sideU, Way sideV, vec3 lies, float near, out vec3 finest ) {
	vec3 other;
	vec3 c = scales( layer, above, true, finest ) * lies.x;
	if ( lies.y > 0.01 ) c += scales( layer, sideU, false, other ) * lies.y;
	if ( lies.z > 0.01 ) c += scales( layer, sideV, false, other ) * lies.z;
	if ( near > 0.0 ) {
		vec3 grain = sampleOf( layer, Way( above.at * 6.4, above.dx * 6.4, above.dy * 6.4, above.shrunk * 6.4 ), 1.0, byGrain, true );
		c *= mix( 1.0, luma( grain ) / max( luma( means[ layer ] ), 0.02 ), 0.35 * near * lies.x );
	}
	return c;
}
/** terRecolor: the picture gives the grain, the palette the color. */
vec3 recolor( vec3 c, vec3 mean, vec3 target ) {
	return mix( c, clamp( target * ( luma( c ) / max( luma( mean ), 0.02 ) ), 0.0, 1.0 ), min( strength, 1.0 ) );
}
/** How bright a picture is at its middle size, by its mean: the higher stands out where two bands meet. */
float heightOf( int layer, Way w ) {
	if ( w.shrunk > 120.0 ) return 1.0;
	return luma( textureGrad( pictures, vec3( w.at / 30.0, float( layer ) ), w.dx / 30.0, w.dy / 30.0 ).rgb ) / max( luma( means[ layer ] ), 0.05 );
}

/** terGrass: \`div\` as in \`sampleOf\`; blurred by so much, as the game has it against shimmer. */
vec3 grassOf( Way w, vec3 P, float div, float often, float salt, float blur, bool quarters ) {
	if ( w.shrunk * blur > 4.0 * div ) return means[ GRASS ];
	Patches p = patchesOf( P, pictureFt * div / often, salt * 17.3, 6.0, salt * 7.0, quarters );
	vec2 at = w.at / div;
	vec2 dx = w.dx * blur / div;
	vec2 dy = w.dy * blur / div;
	float f = smoothstep( 0.25, 0.75, p.f );
	vec3 c = vec3( 0.0 );
	if ( f < 1.0 ) c += laid( GRASS, at, dx, dy, p.turnA, p.shiftA, true ) * ( 1.0 - f );
	if ( f > 0.0 ) c += laid( GRASS, at, dx, dy, p.turnB, p.shiftB, true ) * f;
	return c;
}

/** How much of the floor's foam lies here: spots 8 ft wide, their mean where a pixel holds several. Fainter than the game's .45, as our coast falls off so gently that a wide strip of them lies bare of surf. */
float foamOnFloor( vec3 P ) {
	float many = max( length( dFdx( vAway ) ), length( dFdy( vAway ) ) ) * 0.9 / pictureFt;
	return 0.2 * ( many < 1.0 ? mix( smoothstep( 0.35, 0.7, noise3( P * 0.9 / pictureFt ) ), 0.4, smoothstep( 0.3, 1.0, many ) ) : 0.4 );
}

/** terShallows: the sea's bottom, pale to dark, and foam at the water's edge. */
vec3 shallows( vec3 c, float high, vec3 P ) {
	if ( shoalFt <= 0.0 || high >= 0.0 ) return c;
	float depth = - high;
	vec3 s = mix( mix( c, shallowColor * ( 0.6 + 0.8 * luma( c ) ), 0.55 ), deepColor, smoothstep( 0.0, 1.0, sqrt( depth / shoalFt ) ) );
	if ( depth < 2.5 ) s = mix( s, vec3( 0.9, 0.93, 0.92 ), ( 1.0 - smoothstep( 0.0, 2.5, depth ) ) * foamOnFloor( P ) );
	return mix( c, s, 0.85 );
}

/** landMacro: patches of 420 to 5,200 ft, the green of them dry here and lush there, strata in the rock, and frost near the globe's highest. */
vec3 macro( vec3 c, vec3 P, float high, float rock ) {
	float wide = noise3( P / 5200.0 );
	float mid = noise3( P / 1500.0 + 9.0 );
	float small = noise3( P / 420.0 + 4.0 );
	float green = clamp( ( c.g - c.r ) * 9.0 + 0.15, 0.0, 1.0 ) * ( 1.0 - rock );
	c *= 0.86 + 0.28 * ( wide * 0.5 + mid * 0.35 + small * 0.15 );
	c = mix( c, c * mix( vec3( 0.82, 1.02, 0.92 ), vec3( 1.26, 1.02, 0.62 ), smoothstep( 0.42, 0.68, wide + ( mid - 0.5 ) * 0.45 ) ), green * 0.8 );
	if ( rock > 0.0 ) c *= 1.0 - 0.17 * rock * ( sin( high * 0.22 + noise3( P * 0.01 ) * 5.0 ) * 0.5 + 0.5 );
	if ( peak > 1.0 && high > peak * 0.5 ) {
		float frost = smoothstep( 0.62, 0.9, high / peak + ( noise3( P / 140.0 ) - 0.5 ) * 0.14 ) * ( 1.0 - rock * 0.55 );
		c = mix( c, vec3( 0.86, 0.88, 0.92 ), frost * 0.85 );
	}
	return c;
}

/**
 * landShore: ripples and stones on the beach, and a wet line along the water. Otherwise than the game: it goes no farther from the water than some 200 ft, as far as one can tell by how the ground rises (\`slope\`), and is gone for an eye far off. The game goes by the height alone, and so darkens
 * wide flats that lie a few feet over the sea; the level field about a start stood out of them as a light circle.
 */
vec3 shore( vec3 c, vec3 P, float high, float rock, float slope ) {
	if ( hasSea < 0.5 || high > 42.0 ) return c;
	float sandy = clamp( ( c.r - c.g ) * 14.0 + 0.25, 0.0, 1.0 ) * ( 1.0 - rock );
	float beach = ( 1.0 - smoothstep( 14.0, 40.0, high ) ) * sandy * ( 1.0 - smoothstep( 500.0, 1800.0, length( vAway ) ) );
	if ( beach > 0.0 ) {
		c *= 1.0 - 0.09 * ( sin( dot( P, vec3( 0.71, 0.42, 0.56 ) ) * 1.1 + noise3( P * 0.05 ) * 6.0 ) * 0.5 + 0.5 ) * beach;
		c *= 1.0 + ( noise3( P * 0.013 ) - 0.5 ) * 0.3 * beach;
		float stones = smoothstep( 0.72, 0.8, noise3( P * 1.6 ) ) * smoothstep( 0.45, 0.7, noise3( P * 0.08 ) );
		c = mix( c, c * 0.5, stones * beach * 0.8 );
	}
	float line = 2.0 + noise3( P * 0.035 ) * 3.5;
	float wet = ( 1.0 - smoothstep( line * 0.5, line * 1.7, high ) ) * ( 1.0 - smoothstep( 60.0, 200.0, high / max( slope, 1e-4 ) ) ) * ( 1.0 - smoothstep( 1500.0, 4000.0, length( vAway ) ) );
	return c * mix( 1.0, 0.56, wet * sandy );
}

/** landLit, with SendLandLook's numbers (dasolarsystem.cpp:2660-2687): light in the shade, of the air's color, and warm when the sun is low where the eye is. In the game it is there within the air alone; here it goes as the air's own light does. */
vec3 filled( vec3 light, float turnsUp ) {
	float sunHigh = dot( sunWay, normalize( eye ) );
	float amount = 0.3 * sqrt( clamp( starlight + max( sunHigh, 0.0 ), 0.0, 1.0 ) ) * spread;
	if ( amount <= 0.0 ) return light;
	const vec3 BRIGHT = vec3( 0.3, 0.59, 0.11 );
	float low = sunHigh > - 0.1 ? 1.0 - clamp( sunHigh / 0.35, 0.0, 1.0 ) : 0.0;
	vec3 hue = mix( air / max( dot( air, BRIGHT ), 1e-3 ), vec3( 1.0, 0.78, 0.58 ), low );
	float shade = 1.0 - clamp( dot( light, BRIGHT ), 0.0, 1.0 );
	shade *= shade;
	return ( light + amount * ( 0.6 + 0.4 * turnsUp ) * shade ) * mix( vec3( 1.0 ), hue, 0.12 * shade );
}

/** GlobeFlora.f.glsl for the sea: by its depth, and the poles' ice. */
vec3 seaFromSpace( vec3 P, float high ) {
	vec3 c = shallows( seaAfar * mix( 0.86, 1.14, noise3( P * 0.0023 / pictureFt ) ), high, P );
	return mix( c, means[ SNOW ], clamp( vCorner.z, 0.0, 1.0 ) );
}
/** What every ground gets last: the air over a globe seen from space, the fog and the haze. */
void finish( vec3 c, float sunUp ) {
	if ( veil > 0.0 ) c = mix( c, air * min( sunColor * sunUp + min( starlight, 0.15 ), vec3( 1.0 ) ), veil );
	c = mix( c, fogColor, vFog );
	c = c * ( 1.0 - vHaze.a ) + vHaze.rgb;
	gl_FragColor = vec4( c + dither(), 1.0 );
}
/** NearGlobe.f.glsl: the sun on level water with its glint in the light, which ends at 1. */
vec3 lightOnFarSea( vec3 up, float sunUp ) {
	vec3 H = normalize( sunWay - normalize( vAway ) );
	return clamp( vec3( starlight ) + sunColor * ( sunUp * sunUp + ( sunUp > 0.0 ? pow( max( dot( up, H ), 0.0 ), 150.0 ) : 0.0 ) ), 0.0, 1.0 );
}

void main() {
	vec3 P = vFrom * radius;
	vec3 up = normalize( vFrom );
	vec3 N = normalize( vNormalW );
	float high = unbent( vCorner.x );
	float grown = clamp( vCorner.y, 0.0, 1.0 );
	float turnsUp = dot( N, up );
	float sunUp = max( dot( sunWay, up ), 0.0 );
	// How they go from pixel to pixel, before any pixel leaves.
	vec2 dx = dFdx( vAt );
	vec2 dy = dFdy( vAt );
	float tall = high / pictureFt;
	vec2 dTall = vec2( dFdx( tall ), dFdy( tall ) );
	// Under water that nobody sees through, by its depth or from space: nothing of the pictures is needed. 62 ft of water hide all (flying-look.ts SEA_FRAGMENT, through).
	bool seaHere = hasSea > 0.5 && high < 0.0 && dot( eye, eye ) > 1.0 && hole > 1.5;
	if ( seaHere && ( afar >= 1.0 || high < - 70.0 ) ) {
		finish( afar > 0.0 ? seaFromSpace( P, high ) * lightOnFarSea( up, sunUp ) : deepColor * sunUp, sunUp );
		return;
	}
	float close_ = 1.0 - afar;
	// Under water the game sends H_Land nothing.
	float land = hasSea > 0.5 && dot( eye, eye ) < 1.0 ? 0.0 : airy;

	// Which way u and v go here (rust: ground.rs FACES, the cube's faces), along the ground; across each of them, how the other's rise is left out.
	vec3 o = toOwn * up;
	vec3 a = abs( o );
	vec3 alongU = a.x >= a.y && a.x >= a.z ? vec3( 0.0, sign( o.x ), 0.0 ) : a.y >= a.z ? vec3( - sign( o.y ), 0.0, 0.0 ) : vec3( 0.0, 1.0, 0.0 );
	vec3 alongV = a.x >= a.z || a.y >= a.z ? vec3( 0.0, 0.0, 1.0 ) : vec3( - sign( o.z ), 0.0, 0.0 );
	vec3 risesU = normalize( cross( alongV * toOwn, up ) );
	vec3 risesV = normalize( cross( up, alongU * toOwn ) );
	vec3 lies = pow( abs( vec3( turnsUp, dot( N, risesU ), dot( N, risesV ) ) ), vec3( 4.0 ) );
	lies /= max( lies.x + lies.y + lies.z, 1e-5 );

	Way above = way( vAt, dx, dy );
	Way sideU = way( vec2( vAt.y, tall ), vec2( dx.y, dTall.x ), vec2( dy.y, dTall.y ) );
	Way sideV = way( vec2( vAt.x, tall ), vec2( dx.x, dTall.x ), vec2( dy.x, dTall.y ) );
	// The game's own UV goes twice as fast to the north as to the east. It evens that out for the ground and not for the rest.
	const vec2 GAMES = vec2( 1.0, 2.0 );
	Way uneven = way( vAt * GAMES, dx * GAMES, dy * GAMES );
	vec2 across = ( abs( dx ) + abs( dy ) ) * GAMES;
	float near = full * ( 1.0 - smoothstep( 0.15, 0.6, max( across.x, across.y ) ) );
	by1 = patchesOf( P, pictureFt / 0.45, 0.013, 8.0, 0.0, false );
	by30 = patchesOf( P, pictureFt * 30.0 / 0.9, 0.39, 8.0, 0.0, false );
	by900 = patchesOf( P, pictureFt * 900.0 / 1.4, 11.7, 8.0, 0.0, true );
	if ( near > 0.0 ) byGrain = patchesOf( P, pictureFt / ( 6.4 * 0.45 ), 0.013, 8.0, 0.0, false );

	float rough = clamp( 0.5 + ( mix( unevenness( uneven.at / 60.0 ), unevenness( mat2( 0.8, 0.6, - 0.6, 0.8 ) * uneven.at / 180.0 + vec2( 0.37, 0.71 ) ), 0.5 ) - 0.5 ) * 1.4, 0.0, 1.0 );

	// ---- terrainLook: how much of each of the five
	float w[ 5 ] = float[ 5 ]( 0.0, 0.0, 0.0, 0.0, 0.0 );
	float stepFt = bands.x * 2.0; // AltitudeIncrement
	float ragged = high + rough * close_ * stepFt / 3.0;
	for ( int k = - 2; k <= 2; k ++ ) {
		float h = ragged + float( k ) * stepFt * 0.15;
		int band = hasSea > 0.5 && h <= 0.0 ? 4 : h <= bands.x ? 3 : h <= bands.y ? 2 : h <= bands.z ? 1 : 0;
		w[ band ] += ( 3.0 - abs( float( k ) ) ) / 9.0;
	}
	if ( dryness > 0.0 && ( hasSea < 0.5 || ragged > 0.0 ) ) {
		float dry = ( 1.0 - smoothstep( 0.05, 0.25, grown ) ) * dryness * close_;
		for ( int i = 0; i < 4; i ++ ) {
			w[ 4 ] += w[ i ] * dry;
			w[ i ] *= 1.0 - dry;
		}
	}
	// Rock where it is steep. With air its edge goes by the picture, and it has the color of the ground round it.
	float steep = 1.0 - turnsUp;
	float rock = smoothstep( 0.22, 0.45, steep );
	float cliff = 0.0;
	vec3 cliffColor = vec3( 0.0 );
	float rockHeight = - 1.0;
	if ( land > 0.0 ) {
		// So flat that only the few brightest grains of a picture would bring it to rock.
		if ( steep < 0.02 ) rock = 0.0;
		else {
			rockHeight = heightOf( 0, above );
			float n = noise3( P * 0.21 / pictureFt ) * 0.6 + noise3( P * 0.047 / pictureFt ) * 0.4;
			rock = smoothstep( 0.0, 0.05, ( steep - 0.17 ) * 2.2 + ( rockHeight - 1.0 ) * 0.24 + ( n - 0.5 ) * 0.24 );
		}
		int most = 1;
		for ( int i = 2; i < 5; i ++ ) if ( w[ i ] > w[ most ] ) most = i;
		rock *= close_;
		cliffColor = palette[ most ];
		cliff = rock;
	}
	for ( int i = 0; i < 5; i ++ ) w[ i ] *= 1.0 - rock;
	w[ 0 ] += rock;

	// Grass that covers all of it: what lies beneath shows nowhere, and only the bumps near by would ask for it.
	float grass = dryness > 0.0 ? smoothstep( 0.08, 0.22, grown + rough * 0.1 * close_ ) * ( 1.0 - cliff ) : 0.0;
	bool covered = grass >= 1.0 && near <= 0.0;

	// Where two meet, the higher by its picture stands out.
	int many = 0;
	for ( int i = 0; i < 5; i ++ ) if ( w[ i ] > 0.01 ) many ++;
	if ( ! covered && land > 0.0 && many > 1 ) {
		float h[ 5 ];
		float highest = 0.0;
		for ( int i = 0; i < 5; i ++ ) {
			h[ i ] = w[ i ] > 0.01 ? w[ i ] + 0.35 * ( i == 0 && rockHeight >= 0.0 ? rockHeight : heightOf( i, above ) ) : 0.0;
			highest = max( highest, h[ i ] );
		}
		for ( int i = 0; i < 5; i ++ ) w[ i ] = w[ i ] > 0.01 ? max( h[ i ] - highest + 0.22, 0.0 ) : 0.0;
		float sum = max( w[ 0 ] + w[ 1 ] + w[ 2 ] + w[ 3 ] + w[ 4 ], 1e-4 );
		for ( int i = 0; i < 5; i ++ ) w[ i ] /= sum;
	}

	vec3 c = vec3( 0.0 );
	float total = 0.0;
	int most = 0;
	vec3 finestOfMost = means[ 0 ];
	for ( int i = 0; i < 5; i ++ ) {
		if ( covered || w[ i ] <= 0.01 ) continue;
		vec3 finest;
		vec3 target = i == 0 ? mix( palette[ 0 ], mix( palette[ 0 ], cliffColor * 0.82, 0.9 ), cliff ) : palette[ i ];
		c += recolor( tile( i, above, sideU, sideV, lies, near, finest ), means[ i ], target ) * w[ i ];
		if ( total == 0.0 || w[ i ] > w[ most ] ) {
			most = i;
			finestOfMost = finest;
		}
		total += w[ i ];
	}
	c /= max( total, 1e-4 );
	c *= mix( 0.86, 1.14, noise3( P * 0.0023 / pictureFt ) );

	// Bumps, by how the brightness of the most of them goes.
	vec3 shaded = N;
	if ( near > 0.0 ) {
		const float E = 1.0 / 256.0;
		float here = luma( finestOfMost );
		float overU = luma( sampleOf( most, Way( vAt + vec2( E, 0.0 ), dx, dy, above.shrunk ), 1.0, by1, true ) );
		float overV = luma( sampleOf( most, Way( vAt + vec2( 0.0, E ), dx, dy, above.shrunk ), 1.0, by1, true ) );
		vec2 slope = ( vec2( overU, overV ) - here ) * 0.6 / ( pictureFt * E ) * near;
		shaded = normalize( N - ( risesU * slope.x + risesV * slope.y ) * max( turnsUp, 0.0 ) );
	}
	if ( ! covered ) c = shallows( c, high, P );

	// ---- TerrainLitFlora: grass, then snow
	if ( grass > 0.0 ) {
		vec3 g = mix( grassOf( uneven, P, 450.0, 0.37, 1.0, 24.0, true ), grassOf( uneven, P, 30.0, 0.9, 2.0, 4.0, false ), 0.5 );
		c = mix( c, mix( g, grassOf( uneven, P, 30.0 / 17.0, 1.3, 3.0, 1.0, false ), 0.5 ), grass );
	}
	// The roughness alone lays a little white, 0.05 or so and .35 at most, on half of all ground, warm or not: the game's own.
	float snow = mix( clamp( vCorner.z * 1.25 + ( rough - 0.5 ) * 0.7, 0.0, 1.0 ) * ( 1.0 - 0.8 * smoothstep( 0.45, 0.8, steep ) ), clamp( vCorner.z, 0.0, 1.0 ), afar );
	if ( snow > 0.0 ) {
		vec3 white = textureGrad( pictures, vec3( uneven.at / 30.0, float( SNOW ) ), uneven.dx / 30.0, uneven.dy / 30.0 ).rgb;
		c = mix( c, mix( white, textureGrad( pictures, vec3( uneven.at, float( SNOW ) ), uneven.dx, uneven.dy ).rgb, 0.5 ), snow );
	}
	if ( land > 0.0 && afar < 1.0 ) {
		c = mix( c, macro( c, P, high, cliff ), close_ );
		c = shore( c, P, high, cliff, length( N - up * turnsUp ) );
	}

	// computeLighting: the day's light the air spreads and the stars', by how far the ground turns up, and the sun, of which plants keep their share.
	float shadedUp = dot( shaded, up );
	float ambient = mix( starlight, ( starlight + sunUp ) * 0.5, spread );
	vec3 light = vec3( mix( ambient * mix( 0.15, 1.0, afar ), ambient, ( shadedUp + 1.0 ) / 2.0 ) ) + sunColor * max( dot( shaded, sunWay ), 0.0 ) * sunUp * ( 1.0 - grown * close_ );
	light = clamp( light, 0.0, 1.0 );
	if ( land > 0.0 ) light = filled( light, shadedUp );
	if ( hasSea > 0.5 && high < 0.0 && dot( eye, eye ) > 1.0 ) light *= throughWater;
	c = min( c * light, vec3( 1.0 ) );
	if ( seaHere && afar > 0.0 ) c = mix( c, seaFromSpace( P, high ) * lightOnFarSea( up, sunUp ), afar );
	finish( c, sunUp );
}`;

/** Seen from both sides, or the edge of a hill would let the sky through. */
const groundMaterial = (u: GlobeUniforms, own: Readonly<Record<string, THREE.IUniform>>, farNear: THREE.IUniform<number>): THREE.ShaderMaterial =>
  new THREE.ShaderMaterial({ toneMapped: false, forceSinglePass: true, side: THREE.DoubleSide, vertexShader: VERTEX, fragmentShader: FRAGMENT, uniforms: { ...u, ...own, farNear } });
/** For its program alone (programs.ts). */
export const groundMaterials = (u: GlobeUniforms, own: Readonly<Record<string, THREE.IUniform>>, farNear: THREE.IUniform<number>): THREE.Material[] => [groundMaterial(u, own, farNear)];

/** Of a picture, a side: the game's largest (auglobal.cpp:392-396). */
const SIDE = 256;
const libraryId = (file: string): number | undefined => api.TEXTURE_LIBRARY.find((x) => x.file === file)?.id;

/** The seven in one, each its mean color until it comes. `means`: 0 to 1. */
function layersOf(files: readonly string[], means: readonly THREE.Vector3[], d: GroundDeps): THREE.DataArrayTexture {
  const long = SIDE * SIDE * 4;
  const px = new Uint8Array(long * files.length);
  const whole = new Uint32Array(px.buffer);
  const t = new THREE.DataArrayTexture(px, SIDE, SIDE, files.length);
  t.format = THREE.RGBAFormat;
  t.type = THREE.UnsignedByteType;
  t.colorSpace = THREE.NoColorSpace;
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  t.magFilter = THREE.LinearFilter;
  t.generateMipmaps = true;
  t.anisotropy = 8;
  t.needsUpdate = true;
  // One file may lie in several bands: it is asked for once.
  for (const file of new Set(files)) {
    const layers = files.flatMap((f, i) => (f === file ? [i] : []));
    for (const layer of layers) {
      px.set([...means[layer]!.toArray().map((x) => Math.round(x * 255)), 255], layer * long);
      whole.fill(whole[(layer * long) / 4]!, (layer * long) / 4, ((layer + 1) * long) / 4); // the first texel over all of it
    }
    const id = libraryId(file);
    if (id === undefined) {
      console.error('the texture library has no such ground', file);
      continue;
    }
    d.library(id, SIDE).then(
      (a) => {
        if (d.over() || !a.ok || a.w !== SIDE || a.h !== SIDE) return;
        // The bottom row first, as the game loads it.
        for (const layer of layers) for (let y = 0; y < SIDE; y++) px.set(a.px.subarray(y * SIDE * 4, (y + 1) * SIDE * 4), layer * long + (SIDE - 1 - y) * SIDE * 4);
        t.needsUpdate = true;
      },
      (e: unknown) => console.error('a picture of the ground could not be had', file, e), // its mean color stays
    );
  }
  return t;
}

/** How wide a picture is laid, feet (rust: ground.rs pictures_across): 7.33 on our planets, 6.87 on the moon. */
export function pictureFeet(radius: number): number {
  const asThere = (Math.round(radius / (100 * FEET_PER_METER)) * 2 * 150) / 4;
  return (radius * Math.PI) / 2 / (Math.max(1, Math.round(asThere / 900)) * 900);
}

/** What of the sea's own color its depth has (rust: land_look.rs `sea_look`, `deep`). */
const DEEP = 0.42;

/** The sea's own color on the whole, with its brightest channel at 1, over a third of what is seen through it: WaterPlus.f.glsl `tint`, `seen`. */
function seenThrough(tint: readonly number[], water: THREE.Vector3): THREE.Vector3 {
  const light = water.dot(new THREE.Vector3(0.299, 0.587, 0.114)) / 0.27;
  const base = water.toArray().map((x, k) => x + (tint[k]! * light - x) * tint[3]!);
  const most = Math.max(...base);
  return new THREE.Vector3().fromArray(base.map((x) => 1 - 0.35 * (1 - Math.max(0.05, x / most))));
}

/**
 * Its materials read these of a tile (flying.ts `tile`): `position`, `normal` and `uv` as before, and `corner`, a vec3: feet over the sea's level, growth, snow. The band, the picture and the grass are chosen from them at each pixel.
 * `farNear`: the far things' near plane; the near one has 0. Each picture is its mean color until it comes.
 */
export function groundOf(globe: PreviewWorld['globes'][number], u: GlobeUniforms, farNear: THREE.IUniform<number>, d: GroundDeps): GroundOf {
  const { look } = globe;
  if (!look) throw new Error(`${globe.name} has no look: its world isn't one of the game's planets`);
  const color = (c: readonly number[]): THREE.Vector3 => new THREE.Vector3(c[0], c[1], c[2]);
  const ofLibrary = (file: string): THREE.Vector3 => color(api.LIBRARY_COLOURS[libraryId(file) ?? -1] ?? [128, 128, 128]).divideScalar(255);
  const means = [...look.mean.map(color), ...OVER_GROUND.map(ofLibrary)];
  const pictures = layersOf([...look.pictures, ...OVER_GROUND], means, d);

  // As even as its mean until it comes.
  const roughness = { value: pixelTexture({ w: 1, h: 1, px: new Uint8Array([135, 135, 135, 255]) }, false) };
  let gone = false;
  d.picture(ROUGHNESS).then(
    (p) => {
      if (!p || gone || d.over()) return;
      roughness.value.dispose();
      roughness.value = pixelTexture({ ...p, repeat: true, mipmaps: true }, false);
    },
    (e: unknown) => console.error('the picture that makes the edges of the ground rough could not be had', e),
  );

  const { sea } = look;
  const full = { value: 1 };
  const own = {
    pictures: { value: pictures },
    roughness,
    toOwn: { value: ownTurn(globe.own) },
    pictureFt: { value: pictureFeet(globe.radius) },
    means: { value: means },
    palette: { value: look.palette.map(color) },
    strength: { value: look.strength },
    dryness: { value: look.dry },
    bands: { value: color(look.bands) },
    peak: { value: look.peak },
    hasSea: { value: globe.sea ? 1 : 0 },
    shallowColor: { value: color(sea?.shallow ?? [0, 0, 0]) },
    deepColor: { value: color(sea?.deep ?? [0, 0, 0]) },
    throughWater: { value: seenThrough(sea?.tint ?? SEA_TINT, ofLibrary('SeaWater.png')) },
    seaAfar: { value: sea ? ofLibrary('SeaWater.png').lerp(color(sea.deep).divideScalar(DEEP), sea.tint[3]!) : color([0, 0, 0]) },
    level: { value: globe.sea ? 1 : 0 },
    shoalFt: { value: sea?.overFt ?? 0 },
    airy: { value: globe.air > 0 ? 1 : 0 },
    full,
  };
  const materials = [groundMaterial(u, own, farNear), groundMaterial(u, own, { value: 0 })] as const;
  return {
    materials,
    level(l) {
      full.value = l === 'full' ? 1 : 0;
    },
    dispose() {
      gone = true;
      for (const m of materials) m.dispose();
      pictures.dispose();
      roughness.value.dispose();
    },
  };
}
