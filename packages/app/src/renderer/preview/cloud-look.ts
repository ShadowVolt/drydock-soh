// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// The clouds' shaders and what they read (OpenShoresMain@063e763 src/lib/graphics/resources/shaders, VolCloud* and Cloud): P5's, for clouds.ts. The eye and the depth are far-stage.ts's `FAR_GLSL`, the air air-look.ts's `AIR_GLSL`. What is shared is in core-rs/rust/src/preview/PLANET.md.
//
// Line for line the game's, but for this:
// - its switches that never change are worked in: volFlags 11, deckSplit 1, marchFast 1, labLevel2 1, blurOn 1 with an axis;
// - storms, lightning, dust, a planet's rings and the ambient shade near by are left out;
// - its `depthP` line is `farOff`, and the sun is a way and not a place, as it is in Preview.
import * as THREE from 'three';
import type { PreviewWeather } from '@drydock-soh/core-rs';
import type { CloudsMade, Weathered } from '../../shared/clouds-protocol';
import { weatherMap } from '../../shared/weather-map';
import { AIR_GLSL, CLOUD_LIGHT_GLSL, GAP_GLSL } from './air-look';
import { FAR_GLSL } from './far-stage';
import { COMMON, CORNER, FRAGMENT_TOP } from './flying-look';

/** Of `SetCommon` (auvolclouds.cpp:1096-1120) what clouds need without storms and dust, by its names. */
export interface WeatherUniforms {
  /** The logarithms, as half floats with smaller ones of it, round in longitude: every card filters those, and none need filter whole floats. */
  readonly texWxL: THREE.IUniform<THREE.Texture | null>;
  readonly texCloudNoise: THREE.IUniform<THREE.Data3DTexture | null>;
  readonly offWx: THREE.IUniform<THREE.Vector2>;
  readonly wxCells: THREE.IUniform<THREE.Vector2>;
  /** The layer's radius, from the globe's middle. */
  readonly wxRadius: THREE.IUniform<number>;
  readonly wxNoiseAngle: THREE.IUniform<number>;
  readonly wxCloudScale: THREE.IUniform<number>;
  readonly wxLogRh: THREE.IUniform<number>;
  readonly liftFeet: THREE.IUniform<number>;
  readonly cloudColor: THREE.IUniform<THREE.Vector4>;
}

export function weatherUniforms(w: Weathered, radius: number, noise: THREE.Data3DTexture): WeatherUniforms {
  return {
    texWxL: { value: weatherPicture(w) },
    texCloudNoise: { value: noise },
    offWx: { value: new THREE.Vector2() },
    wxCells: { value: new THREE.Vector2(w.wide, w.tall) },
    wxRadius: { value: radius + w.low },
    wxNoiseAngle: { value: 0 },
    wxCloudScale: { value: w.cloudScale },
    wxLogRh: { value: w.logRh },
    liftFeet: { value: w.lift },
    cloudColor: { value: new THREE.Vector4(w.color[0], w.color[1], w.color[2], 1) },
  };
}

/** The drift of the weather at a moment of the ship's time, ms (SetCommon's offWx and wxNoiseAngle). */
export function drift(u: WeatherUniforms, w: PreviewWeather, moment: number): void {
  const [saturation, vapor] = w.runs.map((turns) => ((turns * moment) / 1_000) % 1) as [number, number];
  u.offWx.value.set(saturation, vapor);
  u.wxNoiseAngle.value = -vapor * 2 * Math.PI;
}

/** The map on the card, as the clouds' thread made it (shared/weather-map.ts). */
function weatherPicture(w: Weathered): THREE.DataTexture {
  const mipmaps = [...(w.map ?? weatherMap(w))];
  const t = new THREE.DataTexture(mipmaps[0]!.data, w.wide, w.tall, THREE.RGFormat, THREE.HalfFloatType);
  t.mipmaps = mipmaps;
  t.generateMipmaps = false;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  t.magFilter = THREE.LinearFilter;
  t.wrapS = THREE.RepeatWrapping;
  t.wrapT = THREE.ClampToEdgeWrapping;
  t.needsUpdate = true;
  return t;
}

/** The noise as a picture of 96 a side with smaller ones of it, and the 64 x 64 of blue noise. The scatter reads the second too. */
export function noisePictures(m: CloudsMade): { readonly cloud: THREE.Data3DTexture; readonly blue: THREE.DataTexture } {
  const side = Math.round(Math.cbrt(m.cloud.length / 4));
  const cloud = new THREE.Data3DTexture(m.cloud as Uint8Array<ArrayBuffer>, side, side, side);
  cloud.format = THREE.RGBAFormat;
  cloud.type = THREE.UnsignedByteType;
  cloud.minFilter = THREE.LinearMipmapLinearFilter;
  cloud.magFilter = THREE.LinearFilter;
  cloud.wrapS = cloud.wrapT = cloud.wrapR = THREE.RepeatWrapping;
  cloud.generateMipmaps = true;
  cloud.needsUpdate = true;
  const across = Math.round(Math.sqrt(m.blue.length));
  const blue = new THREE.DataTexture(m.blue as Uint8Array<ArrayBuffer>, across, across, THREE.RedFormat, THREE.UnsignedByteType);
  blue.minFilter = blue.magFilter = THREE.NearestFilter;
  blue.wrapS = blue.wrapT = THREE.RepeatWrapping;
  blue.needsUpdate = true;
  return { cloud, blue };
}

/**
 * H_VolCloud.glsl: `wxRH`, `cloudColumn`, `cloudShadowAt`. Every shader of the clouds has it. `wxFootFeet` is how much of the world a pixel sees, in feet; under 0 the shader takes it from the next pixel's place.
 */
export const WEATHER_GLSL = `
#define PI_LAB 3.14159265358979

uniform sampler2D texWxL;
uniform sampler3D texCloudNoise;
uniform vec2 offWx;
uniform vec2 wxCells;
uniform float wxRadius;
uniform float wxNoiseAngle;
uniform float wxCloudScale;
uniform float wxLogRh;

float wxFootFeet = -1.;

vec4 cloudNoise(vec3 q, float period)
{
	if(wxFootFeet < 0.)
		return texture(texCloudNoise, q/period);
	return textureLod(texCloudNoise, q/period, log2(max(wxFootFeet/(period/96.), 1.)));
}

float wxLod(vec3 p, float lat)
{
	float fw = wxFootFeet >= 0. ? wxFootFeet/wxRadius : length(fwidth(p));
	float cells = fw/(2.*PI_LAB)*wxCells.x;
	float pole = 1./max(cos(lat), .02);
	return log2(max(max(cells, 1e-3), pole*.5));
}

/** Vapor over saturation: above 1 there are clouds. */
float wxRH(vec3 unit)
{
	float lat = asin(clamp(unit.z, -1., 1.));
	float lon = atan(unit.y, unit.x);
	float lod = wxLod(unit, lat);
	float v = (lat + PI_LAB/2.)/PI_LAB;
	float u = lon/(2.*PI_LAB);
	float lsp = textureLod(texWxL, vec2(u - offWx.x, v), lod).r;
	float lvp = textureLod(texWxL, vec2(u - offWx.y, v), lod).g;
	return exp(lvp - lsp);
}

vec3 cloudNoisePos(vec3 unit)
{
	float ca = cos(wxNoiseAngle), sa = sin(wxNoiseAngle);
	return vec3(unit.x*ca - unit.y*sa, unit.x*sa + unit.y*ca, unit.z)*wxRadius;
}

struct Column
{
	float top;
	float base;
	float edge;
};

Column cloudColumn(vec3 unit, float detail)
{
	Column c;
	float rh = wxRH(unit);
	c.top = 0.;
	c.base = 0.;
	c.edge = .1;
	float cov = rh - 1.;
	if(cov <= 0.)
		return c;
	float tall = mix(.7, 1.05, wxCloudScale);
	vec3 np = cloudNoisePos(unit);
	vec4 n0 = cloudNoise(np, 15000.);
	np += (n0.xyz - .5)*1500.;
	vec4 n = cloudNoise(np, 2600.);
	float billow = n.r*.56 + n.g*.24 + n.b*.10 + n0.a*.16 - .06;
	float fpFeet = wxFootFeet >= 0. ? wxFootFeet : length(fwidth(np));
	detail *= 1. - smoothstep(25., 90., fpFeet);
	if(detail > .02)
	{
		vec4 m = cloudNoise(np + n.gba*21.5, 430.);
		billow += (m.r - .5)*.22*detail + (m.g - .5)*.10*detail;
	}

	float body = (1. - exp(-cov*5.))*mix(.62, 1., clamp(log(max(rh, 1.))/wxLogRh, 0., 1.));
	float eroded = body*1.28 - (1. - billow)*(1.05 - body*.72);
	float fw = max(fpFeet/500., .012);
	c.edge = clamp(fw*2.2, .05, .4);
	if(eroded <= 0.)
		return c;
	c.top = sqrt(eroded)*tall*(.72 + billow*.5);
	c.base = (1. - billow)*.035*min(eroded*3., 1.);
	return c;
}

float cloudShadowAt(vec3 unit)
{
	Column c = cloudColumn(unit, 0.);
	return 1. - exp(-max(c.top - c.base, 0.)*5.);
}
`;

/** H_Dither.glsl, for passes; what has corners has it from flying-look.ts. */
const DITHER = `
vec3 ditherNoise()
{
	float n = fract(52.9829189*fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
	return vec3((n*2. - 1.)/255.);
}
`;
/** What a pass knows of the picture's depth; the open sky is 1e7, as in the game, and nothing counts as farther. */
const SCENE = `${FAR_GLSL}
in vec2 vertUV;
float sceneAt(vec2 uv, vec3 d)
{
	return min(farOff(texture(texDepth, uv).r, d), 1e7);
}
`;

/** VolCloudShadow.f.glsl: columns toward the sun, on all that isn't sky. Multiplied into the picture. The game has two, turned from pixel to pixel, which leaves the shadow's rims dotted. Here four stay in their places, and each begins softly where the cloud is thin, or their rims would show as steps. */
export const SHADOW_FRAGMENT = `${SCENE}${WEATHER_GLSL}${DITHER}
uniform vec3 sunWay;
uniform float shadowStrength;
out vec4 fragColor;

float softShadowAt(vec3 way)
{
	Column c = cloudColumn(normalize(way), 0.);
	float thick = max(c.top - c.base, 0.);
	return (1. - exp(-thick*5.))*smoothstep(0., .4, thick);
}

void main()
{
	float z = texture(texDepth, vertUV).r;
	if(z <= 0. || z >= 1.)
		discard;
	vec3 d = farWay(vertUV);
	float away = farOff(z, d);
	float eyeZ = away*dot(d, camF);
	vec3 P = eyePos + d*away;
	vec3 L = sunWay;
	vec3 up = normalize(P);
	float mu = max(dot(L, up), .15);
	wxFootFeet = max(eyeZ*.002, 40.);
	vec3 hit = normalize(P + L*((wxRadius - length(P))/mu));
	vec3 side = normalize(cross(hit, vec3(.31, .52, .8)));
	vec3 other = cross(hit, side);
	float blur = max(wxFootFeet*3., 160.)/wxRadius;
	float s = 0.;
	if(dot(L, up) > 0.)
		s = (softShadowAt(hit + side*blur) + softShadowAt(hit - side*blur) + softShadowAt(hit + other*blur) + softShadowAt(hit - other*blur))*.25;
	fragColor = vec4(vec3(1. - s*shadowStrength*smoothstep(0., .12, dot(L, up))) + ditherNoise()*1.5, 1.);
}
`;

/** VOL_STEPS (auvolclouds.cpp:16). */
const VOL_STEPS = 72;
/** `slab` (:2881): from where to where the ray is walked, in `liftFeet` over the layer. */
const SLAB = [-0.1, 2.6] as const;

/** VolCloud.f.glsl. Two pictures: the light and how much is hidden; the clouds' mean distance and that of what stands behind them. */
export const MARCH_FRAGMENT = `${SCENE}${WEATHER_GLSL}${AIR_GLSL}
const float SIGMA = 1./42.;
${CLOUD_LIGHT_GLSL}
uniform sampler2D texBlue;
uniform float pixelAngle;
uniform float liftFeet;
uniform int frameIndex;
/** Of a picture drawn by quarters: which of four pixels this is, and 2; else 0, 0, 1. */
uniform ivec4 marchGrid;
uniform vec2 marchSize;

layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec4 fragDist;

float remap(float x, float a, float b)
{
	return clamp((x - a)/max(b - a, 1e-4), 0., 1.);
}

float density(vec3 p, bool detail, out float hn)
{
	float r = length(p);
	vec3 unit = p/r;
	float h = (r - wxRadius)/liftFeet;
	hn = 0.;
	float tall = mix(.7, 1.05, wxCloudScale);
	if(h < -.04 || h >= tall*1.35*1.0001)
		return 0.;
	float rh = wxRH(unit);
	float cov = rh - 1.;
	if(cov <= 0.)
		return 0.;
	float body = (1. - exp(-cov*5.))*mix(.62, 1., clamp(log(max(rh, 1.))/wxLogRh, 0., 1.));
	float top = tall*(.5 + .85*body);
	hn = h/top;
	if(hn >= 1.)
		return 0.;

	float profile = smoothstep(-.04, .03, h)*(1. - smoothstep(.5, 1., hn));
	vec3 np = cloudNoisePos(unit);
	vec4 n0 = cloudNoise(np, 15000.);
	np += (n0.xyz - .5)*1500. + unit*h*liftFeet*1.2;
	vec4 n = cloudNoise(np, 2600.);
	float shape = n.r*.62 + n.g*.26 + n.b*.12;

	float reach = max(body - .12, 0.)*1.14*profile*1.12;
	if(reach <= .01)
		return 0.;
	float d = remap(shape, 1. - reach, 1. - reach*.35);
	if(d <= 0.)
		return 0.;
	if(detail && wxFootFeet < 120.)
	{
		vec4 m = cloudNoise(np + n.gba*21.5, 430.);
		float e = m.r*.5 + m.g*.32 + m.b*.18;
		d = remap(d, (1. - e)*.42*(1. - hn*.3), 1.);
	}
	return d*(.6 + .6*body);
}

float cloudTap(vec3 p)
{
	float hk;
	return density(p, false, hk);
}

void main()
{
	vec2 uv = vertUV;
	ivec2 pix = ivec2(gl_FragCoord.xy);
	if(marchGrid.z > 1)
	{
		pix = pix*marchGrid.z + marchGrid.xy;
		uv = (vec2(pix) + .5)/marchSize;
	}
	vec3 d = farWay(uv);
	float sceneDist = sceneAt(uv, d);
	fragColor = vec4(0.);
	fragDist = vec4(1e7, sceneDist, 0., 0.);

	float rB = wxRadius + (${SLAB[0].toFixed(1)})*liftFeet, rT = wxRadius + ${SLAB[1].toFixed(1)}*liftFeet;
	float eyeR = length(eyePos);
	float b = dot(eyePos, d), cc = dot(eyePos, eyePos);
	float discT = b*b - (cc - rT*rT);
	if(discT <= 0.)
		return;
	float sT = sqrt(discT);
	float t0 = 0., t1 = -b + sT;
	if(eyeR > rT)
	{
		t0 = -b - sT;
		if(t0 < 0.)
			return;
	}
	// Where the ray goes down through the layer's floor and comes up through it again, there are two stretches.
	float discB = b*b - (cc - rB*rB);
	float t2 = 0., t3 = 0.;
	if(eyeR < rB)
		t0 = -b + sqrt(max(discB, 0.));
	else if(discB > 0. && -b - sqrt(discB) > 0.)
	{
		t2 = -b + sqrt(discB);
		t3 = t1;
		t1 = -b - sqrt(discB);
	}
	t1 = min(t1, sceneDist);
	t3 = min(t3, sceneDist);
	if(t1 <= t0)
		return;

	float blue = texelFetch(texBlue, pix & 63, 0).r;
	blue = fract(blue + float(frameIndex & 63)*.61803399);

	cloudPrepare(d, eyePos);

	int samples = int(float(${VOL_STEPS})*clamp(1.1 - t0/30000., .35, 1.));
	float span = (t1 - t0) + max(t3 - t2, 0.);
	float coarse = max(max(span/float(samples)*1.5, 70.), t0*.012);
	float stepLen = coarse;
	float t = t0 + stepLen*blue;
	float T = 1.;
	vec3 sum = vec3(0.);
	float distSum = 0., distW = 0.;
	bool inCloud = false;
	int empty = 0;
	float lastStep = stepLen;
	float segStart = t0;
	for(int i=0; i<samples && (t < t1 || t3 > t2); i++)
	{
		if(t >= t1)
		{
			t = t2 + coarse*blue;
			t1 = t3;
			segStart = t2;
			t2 = t3 = 0.;
			inCloud = false;
			empty = 0;
			stepLen = coarse;
			lastStep = stepLen;
			if(t >= t1)
				break;
		}
		vec3 p = eyePos + d*t;
		float hn;
		wxFootFeet = max(pixelAngle*t, 8.);
		float den = density(p, inCloud, hn);
		if(den <= .001)
		{
			if(inCloud && ++empty > 3)
			{
				inCloud = false;
				stepLen = coarse;
			}
			lastStep = stepLen;
			t += stepLen;
			continue;
		}
		empty = 0;
		if(!inCloud)
		{
			inCloud = true;
			t = max(t - (lastStep > stepLen ? lastStep*.85 : stepLen*.7), segStart);
			stepLen = max(coarse*.33, 22.);
			continue;
		}
		vec3 unit = p/length(p);
		wxFootFeet = max(wxFootFeet, 90.);
		float dayVis = smoothstep(-.1, .25, dot(unit, normalize(ambientSun - p)));
		vec3 col = cloudShade(p, den, hn, 0., dayVis, t);
		float alpha = 1. - exp(-den*SIGMA*stepLen);
		sum += col*alpha*T;
		distSum += t*alpha*T;
		distW += alpha*T;
		T *= 1. - alpha;
		if(T < .02)
			break;
		t += stepLen;
		stepLen = max(coarse*.33, 22.)*(1. + (1. - T)*.8);
	}
	if(distW > 0.)
		fragDist.r = distSum/distW;

	if(distW > 0. && airStrength > 0.)
	{
		float od = 0.;
		vec3 air = airSpan(eyePos, d, 0., fragDist.r, 3, .5, od);
		vec3 Tv = mix(vec3(1.), airViewT(od), .6);
		sum = mix(sum, sum*Tv + airTone(air)*(1. - T)*.45, airStrength);
	}
	fragColor = vec4(sum, 1. - T);
}
`;

/** VolCloudTemporal.f.glsl, whose second picture has beside it what the haze goes by (air-look.ts): the clouds' distance as a mean of what is new round about, each by how much it hides, as the light is spread and blurred as well. A quarter of the picture is new, the rest is the last picture's from where the eye was then, held within what is new round about; where that has nothing to say, what is new is spread. */
export const TEMPORAL_FRAGMENT = `${SCENE}
uniform sampler2D texFresh;
uniform sampler2D texFreshDist;
uniform sampler2D texHist;
uniform sampler2D texHistDist;
uniform ivec4 marchGrid;
uniform vec2 marchSize;
uniform vec3 eyeShift;
uniform vec3 prevF;
uniform vec3 prevR;
uniform vec3 prevU;
uniform vec2 prevTan;
uniform float histWeight;

layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec4 fragDist;

ivec2 freshSize;

vec4 freshAt(ivec2 q)
{
	return texelFetch(texFresh, clamp(q, ivec2(0), freshSize - 1), 0);
}

vec2 freshDistAt(ivec2 q)
{
	return texelFetch(texFreshDist, clamp(q, ivec2(0), freshSize - 1), 0).rg;
}

void main()
{
	freshSize = textureSize(texFresh, 0);
	ivec2 pix = ivec2(gl_FragCoord.xy);
	vec2 uv = (vec2(pix) + .5)/marchSize;
	vec3 d = farWay(uv);
	float sceneDist = sceneAt(uv, d);

	int stride = max(marchGrid.z, 1);
	ivec2 rel = pix - marchGrid.xy;
	ivec2 q = ivec2(floor(vec2(rel)/float(stride)));
	bool fresh = all(equal(q*stride, rel));
	if(stride == 1)
	{
		fragColor = freshAt(q);
		fragDist = vec4(freshDistAt(q).r, sceneDist, 0., 0.);
		return;
	}

	float logScene = log(clamp(sceneDist, 1., 1e7));
	vec4 s9[9];
	float g9[9];
	vec4 lo = vec4(1e9), hi = vec4(-1e9);
	vec4 nearest = vec4(0.);
	float nearestGap = 1e9, nearestCloud = 1e7, cloudDist = 1e7;
	float hides = 0., hidesFar = 0.;
	for(int i=0; i<9; i++)
	{
		ivec2 o = q + ivec2(i - (i/3)*3 - 1, i/3 - 1);
		vec4 s = freshAt(o);
		vec2 sd = freshDistAt(o);
		float g = abs(log(clamp(sd.g, 1., 1e7)) - logScene);
		s9[i] = s;
		g9[i] = g;
		if(sd.r < 1e6)
		{
			hides += s.a;
			hidesFar += s.a*sd.r;
		}
		if(i == 4)
			cloudDist = sd.r;
		if(g < nearestGap)
		{
			nearestGap = g;
			nearest = s;
			nearestCloud = sd.r;
		}
		if(g <= .08)
		{
			lo = min(lo, s);
			hi = max(hi, s);
		}
	}
	vec4 cur = s9[4];
	fragDist = vec4(hides > 0. ? hidesFar/hides : 1e7, sceneDist, 0., 0.);
	bool matched = nearestGap <= .08;
	if(matched && hi == vec4(0.) && cur == vec4(0.))
	{
		fragColor = vec4(0.);
		return;
	}
	if(!matched)
	{
		lo = vec4(-1e9);
		hi = vec4(1e9);
	}
	vec2 qf = vec2(rel)/float(stride);
	ivec2 q0 = ivec2(floor(qf));
	vec2 f = qf - vec2(q0);
	vec4 bw = vec4((1. - f.x)*(1. - f.y), f.x*(1. - f.y), (1. - f.x)*f.y, f.x*f.y);
	bw *= vec4(g9[4] <= .08, g9[5] <= .08, g9[7] <= .08, g9[8] <= .08);
	float bsum = bw.x + bw.y + bw.z + bw.w;
	vec4 spatial = mix(mix(s9[4], s9[5], f.x), mix(s9[7], s9[8], f.x), f.y);
	if(bsum < .999)
	{
		vec4 alone = matched || sceneDist >= nearestCloud ? nearest : vec4(0.);
		spatial = bsum > 1e-4 ? (s9[4]*bw.x + s9[5]*bw.y + s9[7]*bw.z + s9[8]*bw.w)/bsum : alone;
	}

	float w = histWeight;
	float dist = min(min(cloudDist, sceneDist), 2e6);
	vec3 v = d*dist + eyeShift;
	float pz = dot(v, prevF);
	vec2 puv = vec2(.5);
	if(pz <= 1.)
		w = 0.;
	else
	{
		puv = vec2(dot(v, prevR)/(pz*prevTan.x), dot(v, prevU)/(pz*prevTan.y))*.5 + .5;
		if(puv.x < 0. || puv.x > 1. || puv.y < 0. || puv.y > 1.)
			w = 0.;
	}
	if(w > 0.)
	{
		float histScene = texelFetch(texHistDist, clamp(ivec2(puv*marchSize), ivec2(0), ivec2(marchSize) - 1), 0).g;
		bool skyNow = sceneDist >= 1e6, skyThen = histScene >= 1e6;
		if(skyNow != skyThen)
			w = 0.;
		else if(!skyNow && abs(log(max(length(d*sceneDist + eyeShift), 1.)) - log(max(histScene, 1.))) > .08)
			w = 0.;
	}
	vec4 hist = clamp(texture(texHist, puv), lo, hi);
	if(fresh)
		fragColor = mix(cur, hist, w*.5);
	else
		fragColor = w > 0. ? hist : spatial;
}
`;

/** VolCloudBlur.f.glsl, along one axis: five texels, those at another depth or less covered counting less. */
export const BLUR_FRAGMENT = `
uniform sampler2D texCur;
uniform sampler2D texDist;
uniform ivec2 blurAxis;
in vec2 vertUV;
out vec4 fragColor;

void main()
{
	ivec2 c = ivec2(gl_FragCoord.xy);
	vec4 s0 = texelFetch(texCur, c, 0);
	ivec2 size = textureSize(texCur, 0);
	if(s0 == vec4(0.))
	{
		bool empty = true;
		for(int k=-2; k<=2; k++)
			if(k != 0 && texelFetch(texCur, clamp(c + blurAxis*k, ivec2(0), size - 1), 0) != vec4(0.))
				empty = false;
		if(empty)
		{
			fragColor = vec4(0.);
			return;
		}
	}
	float d0 = log(max(texelFetch(texDist, c, 0).g, 1.));
	vec4 sum = s0;
	float weight = 1.;
	for(int k=-2; k<=2; k++)
	{
		if(k == 0)
			continue;
		ivec2 p = clamp(c + blurAxis*k, ivec2(0), size - 1);
		vec4 s = texelFetch(texCur, p, 0);
		float dd = log(max(texelFetch(texDist, p, 0).g, 1.)) - d0;
		float da = min(s.a - s0.a, 0.);
		float w = exp(-float(k*k)/3.)*exp(-dd*dd*60.)*exp(-da*da*18.);
		sum += s*w;
		weight += w;
	}
	fragColor = sum/weight;
}
`;

/**
 * VolCloudUp.f.glsl: from the small picture to the whole, each pixel by those of its four texels that lie about as far.
 * Otherwise than the game: seen from above, the sunlit tops are toned. Their light runs from .8 to 1.2, and the picture ends at 1, so half of them would be one flat white. In the game that is so as well, under the haze to what stands behind them, which here ends at the cloud (air-look.ts).
 * What is under .7 stays, beyond it goes on at two thirds of its rise, and the last bit bends toward .985; the color keeps its hue. `toning`: 0 from below and from within, 1 from the height of the tops on.
 */
export const UP_FRAGMENT = `${SCENE}${GAP_GLSL}
uniform sampler2D texCloud;
uniform sampler2D texDist;
uniform float fade;
uniform float toning;
out vec4 fragColor;

float toned(float x)
{
	float y = min(x, .7 + .68*(x - .7));
	return y < .92 ? y : .985 - .065*exp((.92 - y)/.065);
}

void main()
{
	ivec2 size = textureSize(texCloud, 0);
	vec2 f = vertUV*vec2(size) - .5;
	ivec2 i = ivec2(floor(f));
	f -= vec2(i);
	vec4 c4[4];
	for(int k=0; k<4; k++)
		c4[k] = texelFetch(texCloud, clamp(i + ivec2(k & 1, k >> 1), ivec2(0), size - 1), 0);
	if(c4[0] == vec4(0.) && c4[1] == vec4(0.) && c4[2] == vec4(0.) && c4[3] == vec4(0.))
		discard;
	vec3 way = farWay(vertUV);
	float sceneDist = sceneAt(vertUV, way);
	vec4 sum = vec4(0.);
	float weight = 0.;
	vec4 nearestS = vec4(0.);
	float nearestD = 1e20;
	for(int y=0; y<2; y++)
		for(int x=0; x<2; x++)
		{
			ivec2 p = clamp(i + ivec2(x, y), ivec2(0), size - 1);
			float sd = texelFetch(texDist, p, 0).g;
			float diff = abs(log(max(sd, 1.)) - log(max(sceneDist, 1.)));
			vec4 s = c4[y*2 + x];
			float w = (x == 1 ? f.x : 1. - f.x)*(y == 1 ? f.y : 1. - f.y)/(.002 + diff*diff*40.);
			sum += s*w;
			weight += w;
			if(diff < nearestD)
			{
				nearestD = diff;
				nearestS = s;
			}
		}
	fragColor = (weight > 1e-5 ? sum/weight : nearestS)*fade*cloudsLeft(way);
	// The light is that of what hides, times how much it hides.
	float most = max(fragColor.r, max(fragColor.g, fragColor.b))/max(fragColor.a, 1e-4);
	if(most > .7)
		fragColor.rgb *= mix(1., toned(most)/most, toning);
}
`;

/** VolCloudGlare.f.glsl: the sun's glare, as far as neither clouds nor what is solid cover the sun. Added to the picture. */
export const GLARE_FRAGMENT = `${DITHER}
uniform sampler2D texCloud;
uniform sampler2D texDepth;
uniform vec2 sunUV;
uniform float aspect;
uniform vec3 glareColor;
in vec2 vertUV;
out vec4 fragColor;

float seen(vec2 uv)
{
	if(uv.x < 0. || uv.x > 1. || uv.y < 0. || uv.y > 1.)
		return 0.;
	return (1. - clamp(texture(texCloud, uv).a, 0., 1.))*step(1., texture(texDepth, uv).r);
}

void main()
{
	float open = (seen(sunUV) + seen(sunUV + vec2(.014, 0.)) + seen(sunUV - vec2(.014, 0.)) + seen(sunUV + vec2(0., .02))
			+ seen(sunUV - vec2(0., .02)))/5.;
	if(open <= .002)
		discard;
	float d = length((vertUV - sunUV)*vec2(aspect, 1.));
	float g = (exp(-d*4.5)*.2 + exp(-d*20.)*.34)*open;
	fragColor = vec4(glareColor*g + ditherNoise(), 0.);
}
`;

// ---------------------------------------------------------------- the ball and the sphere, which are things of the far group and not passes

/** A globe's corners (flying-look.ts), and the place in the globe's own frame, of length 1, as the ball lies in it. */
export const SHELL_VERTEX = `${CORNER}
varying vec3 vOwn;
void main() {
	vOwn = position;
	corner( position );
}`;

/** What both have besides: the sun's light on a cloud (labSun, H_VolCloud.glsl; computeSunLight, Cloud.v.glsl). `sunOwn`: the way to the sun in the globe's own frame; `sunDisk`: half the angle it is seen at. */
const SHELL_LIGHT = `
uniform vec4 cloudColor;
uniform float ambient;
uniform vec3 sunOwn;
uniform float sunDisk;
uniform vec3 sunsetColor;

vec3 labSun(vec3 unit, float sunsetF)
{
	float NdotL = dot(unit, sunOwn);
	float sunang = acos(clamp(NdotL, -1., 1.));
	NdotL = max(max(cos(sunang + sunDisk), cos(sunang - sunDisk)), NdotL);
	float sunset = 1. - min(abs(NdotL*4.), 1.);
	return sunColor*max(0., NdotL) + sunsetColor*sunset*sunsetF;
}
`;
const SHELL_TOP = `${FRAGMENT_TOP}${WEATHER_GLSL}${SHELL_LIGHT}
varying vec3 vOwn;
`;

/**
 * VolCloudGlobe.f.glsl: the clouds of a globe far off, painted on a ball, three columns a pixel. The game paints ground and air on it too; here those are there already, so this lays over them the clouds and, by hiding a part, their shadow.
 */
export const BALL_FRAGMENT = `${SHELL_TOP}
uniform float farFade;

void main()
{
	vec3 unit = normalize(vOwn);
	vec3 L = sunOwn;
	float mu = max(dot(normalize(-vAway), normalize(vFrom)), .08);

	float up = max(dot(L, unit), .15);
	vec3 tang = L - unit*dot(L, unit);
	float shadow = cloudShadowAt(normalize(unit + tang*(.06/up)))*.7;
	const vec3 LUMA = vec3(.299, .587, .114);
	vec3 lit = clamp(vec3(ambient) + labSun(unit, 0.), vec3(0.), vec3(1.));
	float left = dot(mix(lit, vec3(ambient), shadow), LUMA)/max(dot(lit, LUMA), 1e-4);

	Column c = cloudColumn(unit, .7);
	Column s = cloudColumn(normalize(unit + tang*.022), 0.);
	float thick = max(c.top - c.base, 0.);
	float op = 0.;
	vec3 cl = vec3(0.);
	if(thick > 0.)
	{
		float e = max(c.edge, .14);
		op = smoothstep(0., e, thick)*(1. - exp(-thick*2.8/mu - .6));
		float occl = 1. - .5*smoothstep(0., .5, s.top - c.top*.8);
		float rel = .82 + .3*min(thick, 1.);
		cl = clamp(vec3(ambient) + labSun(unit, .35)*rel*occl, vec3(0.), vec3(1.15))*cloudColor.rgb;
	}
	vec3 col = cl*(1. - vHaze.a) + vHaze.rgb;
	gl_FragColor = vec4((col + dither())*op, 1. - left*(1. - op))*farFade;
}`;

/**
 * Cloud.f.glsl and Cloud.v.glsl, the client's Old: one bare sphere, one look at the map a pixel, and as much cloud as there is vapor beyond what the air can hold, up to all. Its sunset is .7 (daworldglobe.cpp:5647-5656, DrawClouds 1).
 * Left out: the half percent by which the game shakes the vapor from cell to cell, and an edge finer than its map. The light is each pixel's own and not a corner's.
 */
const OLD_CLOUD = `
/** The light in the first three, and how much is hidden. */
vec4 oldCloud(vec3 unit)
{
	float a = min(wxRH(unit) - 1., 1.);
	if(a <= 0.)
		return vec4(0.);
	return vec4(clamp(vec3(ambient) + labSun(unit, .7), vec3(0.), vec3(1.))*cloudColor.rgb, a);
}
`;
export const SPHERE_FRAGMENT = `${SHELL_TOP}${OLD_CLOUD}${GAP_GLSL}
void main()
{
	vec4 c = oldCloud(normalize(vOwn));
	c.a *= cloudsLeft(normalize(vAway));
	if(c.a <= 0.)
		discard;
	c.rgb = c.rgb*(1. - vHaze.a) + vHaze.rgb;
	gl_FragColor = vec4((c.rgb + dither())*c.a, c.a);
}`;

/**
 * The same as a pass, for the globe one is near while there is a stage, on the finished picture: the far one of the two places where a ray meets the shell, and over it the near one. Each has the haze as far as it is, and what is behind has its own already; that is
 * the same as one haze that ends at the cloud. The game's haze goes on to what stands behind, and draws the planet's edge across a closed bank (air-look.ts HAZE).
 */
export const FLAT_FRAGMENT = `${SCENE}${COMMON}${WEATHER_GLSL}${DITHER}${SHELL_LIGHT}${OLD_CLOUD}${GAP_GLSL}
uniform float pixelAngle;
out vec4 fragColor;

vec4 shellAt(vec3 way, float t, float there)
{
	if(t <= 0. || t >= there)
		return vec4(0.);
	wxFootFeet = pixelAngle*t;
	vec4 c = oldCloud(normalize(eyePos + way*t));
	if(c.a <= 0.)
		return vec4(0.);
	vec4 h = haze(way, t/radius);
	return vec4((c.rgb*(1. - h.a) + h.rgb + ditherNoise())*c.a, c.a);
}

void main()
{
	vec3 way = farWay(vertUV);
	vec2 hit = sphereHit(eye, way, wxRadius/radius)*radius;
	if(hit.y <= 0.)
		discard;
	float there = sceneAt(vertUV, way);
	vec4 far = shellAt(way, hit.y, there);
	vec4 near = shellAt(way, hit.x, there);
	vec4 c = (near + far*(1. - near.a))*cloudsLeft(way);
	if(c.a <= 0.)
		discard;
	fragColor = c;
}
`;
