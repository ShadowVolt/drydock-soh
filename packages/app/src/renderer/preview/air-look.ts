// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// The air as passes over the far things (far-stage.ts): the second air, which makes the game's sky blue, and the haze by the depth of each pixel. And the numbers of the air, which the clouds read as well (clouds.ts). P4's; what is shared is in
// core-rs/rust/src/preview/PLANET.md. **vol** is OpenShoresMain@063e763 src/lib/graphics/auvolclouds.cpp, sh/ src/lib/graphics/resources/shaders.
import * as THREE from 'three';
import type { PreviewWorld } from '@drydock-soh/core-rs';
import type { CloudChoice } from './planet-level';
import { FAR_GLSL, PASS, passMaterial, Whole, type FarPass, type FarView } from './far-stage';
import { COMMON, globeUniforms, NOISE } from './flying-look';
import { ownTurn } from './own-turn';

/** AtmosphereTopMSL, 1,500 m (OpenShoresMain@063e763 src/lib/util/audef.h:1288-1291). */
export const AIR_TOP_FT = 1_500 * 3.280839895013123;
/** From farther than so many radii a shell of air is too thin to see. */
export const AIR_SEEN_RADII = 300;

/** LIGHT_MAX of sh/H_VolCloudLight.glsl: the sun and up to three globes that throw its light back. */
export const LIGHTS = 4;

/** Of AuVolCloudWorld what `SetAir` sends (vol:1365-1385), by its names. Places in the globe's own frame, feet. */
export interface AirUniforms {
  readonly airBeta: THREE.IUniform<THREE.Vector3>;
  readonly airTint: THREE.IUniform<THREE.Vector3>;
  readonly airGain: THREE.IUniform<number>;
  readonly airPeak: THREE.IUniform<number>;
  readonly airMie: THREE.IUniform<number>;
  readonly airH: THREE.IUniform<number>;
  /** 1 up to .6 of the shell's height, 0 from its top on. */
  readonly airStrength: THREE.IUniform<number>;
  readonly airGlow: THREE.IUniform<THREE.Vector3>;
  /** The globe's radius, and the shell's. */
  readonly airGround: THREE.IUniform<number>;
  readonly airTopR: THREE.IUniform<number>;
  readonly airLift: THREE.IUniform<number>;
  readonly lightCount: THREE.IUniform<number>;
  readonly lightPos: THREE.IUniform<THREE.Vector3[]>;
  readonly lightCol: THREE.IUniform<THREE.Vector3[]>;
  readonly lightAir: THREE.IUniform<number[]>;
  readonly ambientDay: THREE.IUniform<number>;
  readonly ambientDark: THREE.IUniform<number>;
  readonly ambientSun: THREE.IUniform<THREE.Vector3>;
  readonly cloudGain: THREE.IUniform<number>;
}
const four = <T>(make: () => T): T[] => Array.from({ length: LIGHTS }, make);
export const airUniforms = (): AirUniforms => ({
  airBeta: { value: new THREE.Vector3() },
  airTint: { value: new THREE.Vector3() },
  airGain: { value: 3.4 },
  airPeak: { value: 1 },
  airMie: { value: 0 },
  airH: { value: 1 },
  airStrength: { value: 0 },
  airGlow: { value: new THREE.Vector3() },
  airGround: { value: 1 },
  airTopR: { value: 1 },
  airLift: { value: 0 },
  lightCount: { value: 0 },
  lightPos: { value: four(() => new THREE.Vector3()) },
  lightCol: { value: four(() => new THREE.Vector3()) },
  lightAir: { value: four(() => 0) },
  ambientDay: { value: 0.5 },
  ambientDark: { value: 0.015 },
  ambientSun: { value: new THREE.Vector3() },
  cloudGain: { value: 1 },
});

const held = (x: number): number => Math.min(1, Math.max(0, x));
/** 0 to 1 as smoothstep has it. */
const smooth = (x: number): number => held(x) * held(x) * (3 - 2 * held(x));
const heightOf = (v: FarView): number => v.light.length() - v.globe.radius;

/** The second air's share by the height: whole up to .6 of the shell's, none from its top on (FillAir, vol:1236-1242). */
const strengthAt = (height: number): number => held(1 - (height - AIR_TOP_FT * 0.6) / (AIR_TOP_FT * 0.4));

/**
 * The haze's density (RenderAtmScatter, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:3016, :3075, :3079): half of it at the ground, all of it from the air's top on. `air`: PreviewWorld's.
 */
export const hazeDensity = (air: number, height: number): number => (air <= 0 ? 0 : Math.min(3, Math.max(0.15, (air * 100) / 40)) * (0.5 + 0.5 * smooth(height / AIR_TOP_FT)));

/** FillAir (vol:1217-1243) for a globe, without fog, as there is no weather. */
function fillOwnAir(u: AirUniforms, v: FarView): void {
  const color = v.globe.airColor.map((c) => c / 255);
  const peak = Math.max(...color, 1e-3); // never black in the game
  const H = AIR_TOP_FT * 0.6;
  const dense = v.globe.air / 0.5;
  const [tau, sunTau, fog] = [0.16 * dense, 0.47 * dense, 0.02];
  const by = (k: number, power: number): [number, number, number] => [0, 1, 2].map((c) => (k * (color[c]! / peak) ** power) / H) as [number, number, number];
  u.airBeta.value.set(...by(sunTau, 4));
  u.airTint.value.set(...by(tau, 2.5));
  u.airGain.value = 3.4;
  u.airPeak.value = 1;
  u.airMie.value = (fog * dense) / H;
  u.airH.value = H;
  u.airStrength.value = v.globe.air > 0 ? strengthAt(heightOf(v)) : 0;
  u.airGround.value = v.globe.radius;
  u.airTopR.value = v.globe.radius + AIR_TOP_FT;
}

interface Light {
  readonly at: THREE.Vector3;
  readonly color: THREE.Vector3;
  readonly air: number;
  readonly score: number;
}

/**
 * FillAir and FillLights (vol:1217-1363), once a picture. `starlight`: that of the place (sky.ts). The game's lists have the suns and bodies of one solar system: so here the globe's own star, and of the other globes those round it. The sun's strength is 1
 * where the globe is, as for all else that it lights (rust: light.rs sunlight).
 */
export function fillAir(u: AirUniforms, v: FarView, world: PreviewWorld, starlight: number): void {
  fillOwnAir(u, v);
  const { globe } = v;
  const middle = new THREE.Vector3().fromArray(globe.middle);
  const own = ownTurn(globe.own);
  /** A place of the world in the globe's own frame. */
  const inOwn = (at: readonly number[]): THREE.Vector3 => new THREE.Vector3().fromArray(at).sub(middle).applyMatrix3(own);
  const eye = v.light;
  const up = eye.clone().normalize();

  const sunAt = inOwn(world.stars[globe.star]!.middle);
  const toSun = sunAt.clone().sub(eye);
  const share = sunAt.lengthSq() / Math.max(toSun.lengthSq(), 1);
  const sun = v.sunColor.clone().multiplyScalar(share);
  const sunBest = Math.max(sun.x, sun.y, sun.z);
  const sunAbove = held((up.dot(toSun.normalize()) + 0.15) / 0.3);
  const lights: Light[] = [{ at: sunAt, color: sun, air: 1, score: sunBest * (0.02 + sunAbove) }];

  let bodies = 0;
  if (sunBest > 0)
    world.globes.forEach((other, k) => {
      if (k === v.of || other.star !== globe.star) return;
      const at = inOwn(other.middle);
      const to = at.clone().sub(eye);
      const away = to.length();
      if (away <= other.radius) return;
      to.divideScalar(away);
      const phi = Math.acos(Math.min(1, Math.max(-1, -to.dot(sunAt.clone().sub(at).normalize()))));
      const lambert = (Math.sin(phi) + (Math.PI - phi) * Math.cos(phi)) / Math.PI;
      const wide = other.radius / away;
      const shine = Math.min(1, 2.6 * Math.sqrt(0.3 * wide * wide * Math.max(0, lambert)));
      if (shine < 0.004) return;
      const above = held((up.dot(to) + 0.1) / 0.2);
      bodies += shine * above;
      if (above > 0) lights.push({ at, color: sun.clone().multiplyScalar(shine / sunBest), air: 0.3, score: shine * above });
    });

  const best = lights.filter((l) => l.score > 0).sort((x, y) => y.score - x.score).slice(0, LIGHTS);
  u.lightCount.value = best.length;
  best.forEach((l, k) => {
    u.lightPos.value[k]!.copy(l.at);
    u.lightCol.value[k]!.copy(l.color);
    u.lightAir.value[k] = l.air;
  });
  u.airGlow.value.setScalar(starlight * 0.14);
  u.ambientDay.value = 0.5;
  u.ambientDark.value = starlight * 0.07 + bodies * 0.05;
  u.ambientSun.value.copy(sunAt);
  u.airLift.value = Math.min(0.025, bodies * (1 - sunAbove));
  u.cloudGain.value = 1;
}

/**
 * sh/H_VolCloudAir.glsl and H_VolCloudGlobeAir.glsl, line for line but for the ambient shade near by (texAO), which is left out: the uniforms of `AirUniforms` but `airTopR` and the last four, and `airSpan`, `airRest`, `airViewT`, `airTone`. The scatter has it and the
 * clouds' march.
 */
export const AIR_GLSL = `
#define LIGHT_MAX ${LIGHTS}
uniform vec3 airBeta;
uniform vec3 airTint;
uniform float airLift;
uniform float airPeak;
uniform float airGain;
uniform float airMie;
uniform float airH;
uniform float airStrength;
uniform vec3 airGlow;
uniform int lightCount;
uniform vec3 lightPos[LIGHT_MAX];
uniform vec3 lightCol[LIGHT_MAX];
uniform float lightAir[LIGHT_MAX];

float airAlt(vec3 p);
float airOD(vec3 p, vec3 L);
vec3 airUp(vec3 p);
float lightVis(vec3 p, vec3 L);

vec3 airSunT(float od)
{
	return exp(-airBeta*od*od/(3.*airH));
}

vec3 airViewT(float od)
{
	return exp(-(airTint + vec3(airMie))*od);
}

vec3 airWarm(vec3 sunT)
{
	return sunT/max(max(sunT.r, max(sunT.g, sunT.b)), .25);
}

vec3 airSky(float cosT, vec3 col, vec3 sunT, float rho, float cosZ)
{
	float g = .8, g2 = g*g;
	float mie = .12*(1. - g2)/pow(1. + g2 - 2.*g*cosT, 1.5);
	float ray = .75*(1. + cosT*cosT);
	float dim = .2 + .8*smoothstep(-.03, .35, cosZ);
	float low = 1. - smoothstep(0., .4, cosZ);
	float toward = cosT*.5 + .5;
	vec3 warm = airWarm(sunT);
	vec3 tintLight = airTint*airGain;
	return (tintLight*ray*pow(sunT, vec3(.3))*dim + vec3(airMie*mie*3.)*warm
			+ warm*(tintLight.r + tintLight.g + tintLight.b)*.55*low*toward*toward*toward)*col*rho;
}

vec3 airSpan(vec3 eye, vec3 d, float t0, float t1, int steps, float jitter, inout float od)
{
	vec3 sum = vec3(0.);
	float dt = (t1 - t0)/float(steps);
	for(int i=0; i<steps; i++)
	{
		vec3 p = eye + d*(t0 + dt*(float(i) + jitter));
		float rho = exp(-max(airAlt(p), 0.)/airH);
		float dOD = rho*dt;
		vec3 Tv = airViewT(od + dOD*.5);
		vec3 s = vec3(0.);
		int direct = lightCount < 2 ? lightCount : 2;
		for(int k=0; k<direct; k++)
		{
			vec3 L = normalize(lightPos[k] - p);
			float vis = lightVis(p, L);
			if(vis > 0.)
				s += airSky(dot(d, L), lightCol[k]*lightAir[k], airSunT(airOD(p, L)), rho, dot(airUp(p), L))*vis;
		}
		sum += (s + airTint*airGain*airGlow*rho)*Tv*dt;
		od += dOD;
	}
	return sum;
}

vec3 airRest(vec3 eye, vec3 d, float od)
{
	vec3 sum = vec3(0.);
	for(int k=2; k<lightCount; k++)
	{
		vec3 L = normalize(lightPos[k] - eye);
		sum += airSky(dot(d, L), lightCol[k]*lightAir[k], vec3(1.), 1., 1.)*lightVis(eye, L)*od;
	}
	return sum;
}

vec3 airTone(vec3 s)
{
	float m = max(max(s.r, s.g), max(s.b, 1e-6));
	return s/m*(1. - exp(-m*1.25))*airPeak;
}
uniform float airGround;

vec3 airUp(vec3 p)
{
	return normalize(p);
}

float airAlt(vec3 p)
{
	return length(p) - airGround;
}

float airOD(vec3 p, vec3 L)
{
	float r = length(p);
	float X = airGround/airH, h = (r - airGround)/airH;
	h = max(h, 0.);
	float cosZ = dot(p, L)/r;
	float c = sqrt(X + h);
	if(cosZ >= 0.)
		return airH*exp(-h)*c/(c*cosZ + 1.);
	float x0 = sqrt(max(1. - cosZ*cosZ, 0.))*(X + h);
	float c0 = sqrt(x0);
	return airH*(2.*c0*exp(min(X - x0, 40.)) - c/(1. - c*cosZ)*exp(-h));
}

float lightVis(vec3 p, vec3 L)
{
	float r = length(p);
	float cosZ = dot(p, L)/r;
	float rim = -sqrt(max(1. - airGround*airGround/(r*r), 0.));
	return smoothstep(rim - .05, rim + .03, cosZ);
}
`;

/**
 * sh/H_VolCloudLight.glsl, after `AIR_GLSL`: `cloudPrepare` and `cloudShade`, with the last four of `AirUniforms`. For what shades clouds alone, as it calls what only that has: before it stands `const float SIGMA`, after it `float cloudTap(vec3 p)`.
 * Two uniforms more are the clouds' own: `cloudColor`, a vec4, and `lightTaps`, an int.
 */
export const CLOUD_LIGHT_GLSL = `
uniform vec4 cloudColor;
uniform float ambientDay;
uniform float ambientDark;
uniform float cloudGain;
uniform vec3 ambientSun;

uniform int lightTaps;

float cloudTap(vec3 p);

float lightPhase[LIGHT_MAX];
float lightForward[LIGHT_MAX];

void cloudPrepare(vec3 d, vec3 eye)
{
	float g = .72, g2 = g*g, g3 = -.2;
	for(int k=0; k<lightCount; k++)
	{
		float cosT = dot(d, normalize(lightPos[k] - eye));
		float ph = .8*(1. - g2)/(12.566*pow(1. + g2 - 2.*g*cosT, 1.5))
				+ .2*(1. - g3*g3)/(12.566*pow(1. + g3*g3 - 2.*g3*cosT, 1.5));
		lightPhase[k] = mix(1., ph*12.566, .55);
		lightForward[k] = smoothstep(.55, .98, cosT);

		if(lightAir[k] < .5)
		{
			float c = max(cosT, 0.);
			lightPhase[k] = .08 + 5.*pow(c, 28.) + 1.2*pow(c, 6.);
		}
	}
}

vec3 cloudShade(vec3 p, float den, float hn, float storm, float dayVis, float dist)
{
	vec3 lit = vec3(0.);
	for(int k=0; k<lightCount; k++)
	{
		vec3 L = normalize(lightPos[k] - p);
		float vis = lightVis(p, L);
		if(vis <= 0.)
			continue;
		float tauL = 0.;
		const float ls = 38.;
		bool near = k == 0 && dist <= 16000.;
		bool three = near && lightTaps == 3;
		int n = three ? 3 : near ? 5 : 2;
		// One loop for both ways, with one tap written in it: each tap written out has the whole density in it, and the driver builds that anew.
		for(int j=0; j<n; j++)
		{
			float s = three ? (j == 0 ? 38. : j == 1 ? 156. : 262.) : ls*(1. + float(j)*.7);
			float at = three ? (j == 0 ? 19. : j == 1 ? 174. : 543.) : s*(float(j) + .5);
			tauL += cloudTap(p + L*at)*s;
		}
		tauL *= SIGMA*.8;

		float beer = lightAir[k] < .5 ? exp(-tauL*.7) : max(exp(-tauL), .62*exp(-tauL*.22));
		float powder = 1. - exp(-tauL*2. - den*2.5);

		float fw = lightForward[k];
		float shape = mix(1., powder, .5*(1. - fw)) + fw*exp(-tauL*2.5)*2.;
		lit += lightCol[k]*airWarm(airSunT(airOD(p, L)))*vis*beer*shape*lightPhase[k]*1.25;
	}
	float amb = (ambientDay*dayVis + ambientDark)*mix(.72 - .25*storm, 1.15, clamp(hn, 0., 1.));
	return (vec3(amb) + lit*cloudGain)*cloudColor.rgb;
}
`;

/** The numbers of the picture's grain: the game's blue noise, and until that is there an even one (H_Dither.glsl's), for a march's first step and against bands. */
const GRAIN = `
uniform sampler2D texBlue;
uniform float blueOn;
float grain() {
	return blueOn > 0.5 ? texelFetch( texBlue, ivec2( gl_FragCoord.xy ) & 63, 0 ).r : fract( 52.9829189 * fract( dot( gl_FragCoord.xy, vec2( 0.06711056, 0.00583715 ) ) ) );
}
`;

/** VolCloudScatter.f.glsl. Two lines are otherwise: the depth is this projection's (`farOff`), and the picture isn't shaded near by (texAO). */
const SCATTER = `${FAR_GLSL}${AIR_GLSL}${GRAIN}
uniform sampler2D texScene;
uniform float airTopR;
uniform float airFromOn;
uniform vec3 airFromRel;
in vec2 vertUV;
out vec4 fragColor;

vec3 airSkyDir(vec3 o, vec3 d)
{
	float r = length(o);
	vec3 up = o/r;
	float k = clamp(airGround/r, 0., 1.);
	float sMin = .002 - sqrt(max(1. - k*k, 0.));
	float sE = dot(d, up);
	if(sE >= sMin)
		return d;
	vec3 h = d - up*sE;
	float hl = length(h);
	h = hl > 1e-5 ? h/hl : normalize(cross(up, vec3(.31, .52, .8)));
	return h*sqrt(1. - sMin*sMin) + up*sMin;
}

void main()
{
	float z = textureLod(texDepth, vertUV, 0.).r;
	if(z <= 0.)
	{
		fragColor = vec4(texelFetch(texScene, ivec2(gl_FragCoord.xy), 0).rgb, 1.);
		return;
	}
	vec3 d = farWay(vertUV);
	float b = dot(eyePos, d), cc = dot(eyePos, eyePos);
	float disc = b*b - (cc - airTopR*airTopR);
	float t1 = -b + sqrt(max(disc, 0.));
	float g = b*b - (cc - airGround*airGround);
	if(g > 0. && -b - sqrt(g) > 0.)
		t1 = -b - sqrt(g);
	t1 = min(t1, farOff(z, d));
	vec3 o = eyePos;
	if(airFromOn > .5)
	{
		bool ground = z < 1. || (g > 0. && -b - sqrt(g) > 0.);
		o = eyePos + airFromRel;
		float ta = 1e30;
		if(ground)
		{
			vec3 pa = d*t1 - airFromRel;
			ta = max(length(pa), 1e-3);
			d = pa/ta;
		}
		else
			d = airSkyDir(o, d);
		b = dot(o, d);
		cc = dot(o, o);
		t1 = min(ta, -b + sqrt(max(b*b - (cc - airTopR*airTopR), 0.)));
		g = b*b - (cc - airGround*airGround);
		if(g > 0. && -b - sqrt(g) > 0.)
			t1 = min(t1, -b - sqrt(g));
	}
	float blue = grain();
	float od = 0.;
	vec3 s = airSpan(o, d, 0., t1, 8, fract(blue + .5), od);
	s += airRest(o, d, od);
	vec3 T = airViewT(od);
	vec3 src = texelFetch(texScene, ivec2(gl_FragCoord.xy), 0).rgb;
	if(z < 1.)
		src = src*(1. + airLift*40.) + airLift*vec3(.024, .027, .034);
	vec3 col = src*T + airTone(s);
	col = mix(src, col, airStrength);
	fragColor = vec4(col + (blue - .5)/255., 1.);
}
`;

type Uniforms = Readonly<Record<string, THREE.IUniform>>;
export const scatterMaterial = (uniforms: Uniforms): THREE.ShaderMaterial => passMaterial({ fragmentShader: SCATTER, uniforms: { ...uniforms } });
/** Colors with their share taken in, over what is there. */
export const hazeMaterial = (uniforms: Uniforms): THREE.ShaderMaterial =>
  passMaterial({ fragmentShader: HAZE, uniforms: { ...uniforms }, blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor });

/** A pass's material, made at its first picture with the uniforms that picture brings: they are the same objects from then on (FarPass.draw). */
function once(make: (shared: Readonly<Record<string, THREE.IUniform>>) => THREE.ShaderMaterial): { of(shared: Readonly<Record<string, THREE.IUniform>>): THREE.ShaderMaterial; dispose(): void } {
  let made: THREE.ShaderMaterial | null = null;
  return { of: (shared) => (made ??= make(shared)), dispose: () => made?.dispose() };
}

/**
 * The second air (DrawScatter, vol:1605-1671; sh/VolCloudScatter.f.glsl, 8 steps a pixel, never the table): `replaces`, at PASS.scatter. Left out from the shell's top on, under water, and with the old clouds:
 * the game draws it beside the new ones alone (daworldglobe.cpp:5583-5588).
 */
export function scatterPass(blue: () => THREE.Texture | null, clouds: () => CloudChoice = () => 'new'): FarPass {
  const own = { texBlue: { value: null as THREE.Texture | null }, blueOn: { value: 0 }, texScene: { value: null as THREE.Texture | null }, airFromOn: { value: 0 }, airFromRel: { value: new THREE.Vector3() } };
  const material = once((shared) => scatterMaterial({ ...shared, ...own }));
  const whole = new Whole();
  return {
    order: PASS.scatter,
    how: 'replaces',
    wants: (v, level) => level !== 'simple' && clouds() === 'new' && !v.wet && v.globe.air > 0 && strengthAt(heightOf(v)) > 0,
    draw(renderer, v, { from, to, far, air }) {
      own.texBlue.value = blue();
      own.blueOn.value = own.texBlue.value ? 1 : 0;
      own.texScene.value = from;
      own.airFromOn.value = v.above ? 1 : 0;
      own.airFromRel.value.subVectors(v.light, v.eye);
      whole.draw(renderer, material.of({ ...far, ...air }), to);
    },
    forget: () => undefined, // it keeps nothing
    dispose() {
      material.dispose();
      whole.dispose();
    },
  };
}

/**
 * The view from above looks down on the ship through a gap in the clouds. Ours: the game leaves out all of them once the eye is over their floor (daworldglobe.cpp:5590-5592), with the head up too. `gapWay`: from the eye to the ship; `gap`: the cosines of where the gap
 * begins and where it is whole, and how far it is open, 0 for no gap. For the clouds as they are laid over the picture, and for the haze, which ends at them.
 */
export const GAP_GLSL = `
uniform vec3 gapWay;
uniform vec3 gap;
float cloudsLeft( vec3 way ) {
	return gap.z > 0.0 ? 1.0 - gap.z * smoothstep( gap.x, gap.y, dot( way, gapWay ) ) : 1.0;
}
`;
export interface Gap {
  readonly gapWay: THREE.IUniform<THREE.Vector3>;
  readonly gap: THREE.IUniform<THREE.Vector3>;
}

/** What the clouds' march leaves for the haze: how much of the picture they hide (the fourth of `light`), and their mean distance (the first of `distance`), feet, 1e7 for none. Both of one size, smaller than the picture. */
export interface CloudCover {
  readonly light: THREE.Texture;
  readonly distance: THREE.Texture;
  /** How much of them the picture has (their `fade`). */
  readonly share: number;
  /** Where they are left out before the ship. */
  readonly open: Gap;
}

/**
 * AtmScatter.f.glsl's own ends of the way through the air, by the depth; the light along it is `haze`, which every globe's shaders have.
 * Otherwise than the game: before a cloud the way ends at the cloud, and before a half open one half the light is that of either way. The game's ends at what stands behind the cloud, and so its planet's edge is seen through the thickest cloud
 * (its haze reads the depth picture alone, vol:2466-2550, into which no cloud is drawn). Where there is no cloud nothing is changed.
 */
const HAZE = `${FAR_GLSL}${COMMON}${NOISE}${GAP_GLSL}
uniform sampler2D texCloud;
uniform sampler2D texCloudDist;
uniform float cloudShare;
in vec2 vertUV;
out vec4 fragColor;
/** How much the clouds hide here, by the same four texels and shares as they are laid over the picture with (cloud-look.ts UP_FRAGMENT), and how far off they are, feet. */
vec2 cloudHere( float there ) {
	ivec2 size = textureSize( texCloud, 0 );
	vec2 f = vertUV * vec2( size ) - 0.5;
	ivec2 i = ivec2( floor( f ) );
	f -= vec2( i );
	float weight = 0.0, hides = 0.0, known = 0.0, far = 0.0;
	for ( int k = 0; k < 4; k ++ ) {
		ivec2 o = ivec2( k & 1, k >> 1 );
		ivec2 p = clamp( i + o, ivec2( 0 ), size - 1 );
		vec2 d = texelFetch( texCloudDist, p, 0 ).rg;
		float diff = log( max( d.g, 1.0 ) ) - log( clamp( there, 1.0, 1e7 ) );
		float w = ( o.x == 1 ? f.x : 1.0 - f.x ) * ( o.y == 1 ? f.y : 1.0 - f.y ) / ( 0.002 + diff * diff * 40.0 );
		float a = texelFetch( texCloud, p, 0 ).a * w;
		weight += w;
		hides += a;
		if ( d.r < 1e6 ) {
			known += a;
			far += a * d.r;
		}
	}
	return known > 0.0 ? vec2( clamp( hides / weight, 0.0, 1.0 ) * cloudShare, far / known ) : vec2( 0.0 );
}
void main() {
	float z = textureLod( texDepth, vertUV, 0. ).r;
	if ( z <= 0.0 ) discard;
	vec3 ray = farWay( vertUV );
	float end = 1e9;
	vec2 ground = sphereHit( eye, ray, 1.0 );
	if ( ground.y > 0.0 && ground.x > 0.0 ) end = ground.x;
	vec2 cloud = cloudShare > 0.0 ? cloudHere( farOff( z, ray ) ) : vec2( 0.0 );
	cloud.x *= cloudsLeft( ray );
	if ( z < 1.0 ) {
		// Far off the depth is coarse, and the sea's own ball the better answer.
		float there = farOff( z, ray );
		if ( ( there + there * there * 4e-7 / farNear * dot( ray, camF ) ) / radius < end ) end = there / radius;
	}
	vec4 h = cloud.x < 0.998 ? haze( ray, end ) : vec4( 0.0 );
	if ( cloud.x > 0.0 ) h = mix( h, haze( ray, min( end, cloud.y / radius ) ), cloud.x < 0.998 ? cloud.x : 1.0 );
	if ( h.a <= 0.0 ) discard;
	fragColor = vec4( h.rgb + dither(), h.a );
}
`;

/**
 * The haze of flying-look.ts `haze` (sh/AtmScatter.f.glsl) for the globe the view goes by, by each pixel's depth: `blends`, last of all, at PASS.haze. While there is a stage that globe's own materials leave it out (GlobeUniforms.density at 0), and keep it for every other globe.
 * `clouds`: those that were laid over this picture, null for none.
 */
export function hazePass(clouds: () => CloudCover | null): FarPass {
  const u = globeUniforms();
  const own = { texCloud: { value: null as THREE.Texture | null }, texCloudDist: { value: null as THREE.Texture | null }, cloudShare: { value: 0 }, gapWay: { value: new THREE.Vector3() }, gap: { value: new THREE.Vector3() } };
  const material = once((shared) => hazeMaterial({ ...shared, ...u, ...own }));
  const whole = new Whole();
  return {
    order: PASS.haze,
    how: 'blends',
    wants: (v, level) => level !== 'simple' && !v.wet && v.globe.air > 0 && v.eye.length() < v.globe.radius * AIR_SEEN_RADII,
    draw(renderer, v, { to, far }) {
      const { radius, air, airColor } = v.globe;
      u.eye.value.copy(v.eye).divideScalar(radius);
      u.radius.value = radius;
      u.top.value = (radius + AIR_TOP_FT) / radius;
      u.density.value = hazeDensity(air, heightOf(v));
      u.air.value.fromArray(airColor).divideScalar(255);
      u.sunWay.value.copy(v.sunWay);
      u.sunColor.value.copy(v.sunColor);
      const c = clouds();
      own.texCloud.value = c?.light ?? null;
      own.texCloudDist.value = c?.distance ?? null;
      own.cloudShare.value = c?.share ?? 0;
      if (c) {
        own.gapWay.value.copy(c.open.gapWay.value);
        own.gap.value.copy(c.open.gap.value);
      }
      whole.draw(renderer, material.of({ ...far }), to);
    },
    forget: () => undefined, // it keeps nothing
    dispose() {
      material.dispose();
      whole.dispose();
    },
  };
}
