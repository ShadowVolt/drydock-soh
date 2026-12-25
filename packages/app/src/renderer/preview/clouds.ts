// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// The clouds of Preview's planets: a volume marched over the far things for the globe one is near, a painted ball for one far off, and plain spheres where there is no stage. P5's; what is shared is in core-rs/rust/src/preview/PLANET.md.
// **vol** is OpenShoresMain@063e763 src/lib/graphics/auvolclouds.cpp.
import * as THREE from 'three';
import { coreModule, type PreviewWorld } from '@drydock-soh/core-rs';
import type { CloudsAnswer, CloudsAsk, CloudsMade, Weathered } from '../../shared/clouds-protocol';
import { BALL_FRAGMENT, BLUR_FRAGMENT, drift, FLAT_FRAGMENT, GLARE_FRAGMENT, MARCH_FRAGMENT, noisePictures, SHADOW_FRAGMENT, SHELL_VERTEX, SPHERE_FRAGMENT, TEMPORAL_FRAGMENT, UP_FRAGMENT, weatherUniforms, type WeatherUniforms } from './cloud-look';
import { AIR_TOP_FT, hazeDensity, type CloudCover, type Gap } from './air-look';
import { farUniforms, PASS, passMaterial, Whole, type FarPass, type FarView } from './far-stage';
import { globeUniforms, type GlobeUniforms } from './flying-look';
import { CLOUD_DIVISOR, type Drawn, type PlanetLevel } from './planet-level';
import { ownTurn } from './own-turn';

/** Where a globe stands in the order of the picture, as flying.ts has it for its air, ground and sea. */
export interface GlobeSeen {
  readonly u: GlobeUniforms;
  /** The `renderOrder` for what of its clouds is drawn with the far things: after its sea, before the next nearer globe. */
  readonly order: number;
  /** From the eye to its middle, feet. */
  readonly away: number;
}

export interface Clouds {
  /** The balls and the spheres, about each globe's middle in the world's frame. flying.ts puts it beside the globes. */
  readonly group: THREE.Group;
  /**
   * The shadow (PASS.shadow, `blends` by multiplying, .62 strong, vol:1139-1158) and the march (PASS.clouds, `blends`): the march at `CLOUD_DIVISOR`, the picture before taken along, two blurs and the laying over (DrawVolume, vol:2836-2943). The shadow is
   * left out at `medium`. Both fade from a tenth of an orbit from the globe to three tenths, where the ball has taken over (daworldglobe.cpp:5764-5771).
   */
  readonly passes: readonly FarPass[];
  /** CreateBlueNoise, for the second air as well. */
  readonly blue: THREE.Texture;
  /** The clouds the march laid over this picture, for the haze after it; null where it drew none. */
  readonly cover: CloudCover | null;
  /** Before each picture, all globes by their places. `view` null: no globe is near. With the old clouds (Cloud.f.glsl) and at `simple` spheres stand for march and ball, for the near globe as a pass where there is a stage. */
  follow(moment: number, globes: readonly GlobeSeen[], view: FarView | null, drawn: Drawn): void;
  /** It must not throw. */
  dispose(): void;
}

/** What the thread worked out is kept for the page, as the sky is: Preview ends and begins again with the same. */
let kept: Promise<CloudsMade> | null = null;

function ask(globes: number): Promise<CloudsMade> {
  return new Promise((made, failed) => {
    const worker = new Worker(new URL('../../worker/clouds-worker.ts', import.meta.url), { type: 'module', name: 'clouds' });
    const end = (say: () => void): void => {
      worker.terminate();
      say();
    };
    worker.addEventListener('message', ({ data }: MessageEvent<CloudsAnswer>) => end(() => ('made' in data ? made(data.made) : failed(new Error(data.failed)))));
    worker.addEventListener('error', (e) => end(() => failed(new Error(e.message || "the clouds' worker couldn't be started"))));
    worker.postMessage({ core: coreModule(), globes } satisfies CloudsAsk);
  });
}

/** The clouds of a world, once they are worked out. Refused, the world has none and all else goes on, and the next run asks again. */
export async function bringClouds(world: PreviewWorld): Promise<Clouds> {
  kept ??= ask(world.globes.length);
  try {
    return cloudsOf(world, await kept);
  } catch (e) {
    kept = null;
    throw e;
  }
}

/** Half of FeetPerOrbit (OpenShoresMain@063e763 src/lib/util/audef.h:1354-1357), and from where to where, as shares of it, the ball takes over from the march (daworldglobe.cpp:5764-5767): a tenth to three tenths of an orbit. */
const HALF_ORBIT_FT = (214_800 * 3.280839895013123) / 2;
const HAND_FROM = 0.2;
const HAND_OVER = 0.4;
/** A globe that looks smaller than this, by its radius over its distance, shows no cloud (flying.ts LEAST_SEEN). */
const LEAST_SEEN = 3e-4;
/** DrawShadow's (daworldglobe.cpp:5427). */
const SHADOW_STRENGTH = 0.62;

/** How far the ball has taken over for an eye so far from the globe's middle, 0 to 1. */
export function handOver(away: number): number {
  const t = Math.min(1, Math.max(0, (away - HALF_ORBIT_FT * HAND_FROM) / (HALF_ORBIT_FT * HAND_OVER)));
  return t * t * (3 - 2 * t);
}

/** How far the clouds between an eye above and its ship are left out, by the heights of both over the layer's floor, in its `liftFeet`: only while the eye is over the floor and the ship not over the highest tops (cloud-look.ts, `tall` * 1.35). */
export function gapAt(eye: number, ship: number): number {
  const smooth = (x: number): number => {
    const t = Math.min(1, Math.max(0, x));
    return t * t * (3 - 2 * t);
  };
  return smooth((eye + 0.3) / 0.3) * smooth((1.42 - ship) / 0.3);
}

/** The gap before the ship in the view from above, its way in the globe's own frame. */
function openBefore(open: Gap, v: FarView, wx: WeatherUniforms): void {
  const [up, lift] = [wx.wxRadius.value, wx.liftFeet.value];
  const way = open.gapWay.value.copy(v.light).sub(v.eye);
  const away = Math.max(way.length(), 1);
  way.divideScalar(away);
  const wide = Math.min(1.2, Math.atan(v.shipReach / away));
  open.gap.value.set(Math.cos(wide * 1.6 + 0.12), Math.cos(wide), v.above ? gapAt((v.eye.length() - up) / lift, (v.light.length() - up) / lift) : 0);
}
const gapOf = (): Gap => ({ gapWay: { value: new THREE.Vector3() }, gap: { value: new THREE.Vector3() } });

/**
 * The old clouds' ambient light, as the game has it within the air: the stars' and twice the day's where the one stands who sees them (atmillum, daworldglobe.cpp:3042-3047). Here it goes up through the shell and doesn't end at its top. `height`: over the sea, feet;
 * `toSun`: the cosine of the sun's angle from straight up there.
 */
export function oldAmbient(starlight: number, height: number, toSun: number): number {
  const t = Math.min(1, Math.max(0, (height / AIR_TOP_FT - 0.45) / 0.55));
  return Math.min(1, starlight + 2 * Math.max(0, toSun) * (1 - t * t * (3 - 2 * t)));
}

/** How far the clouds' tops are toned (cloud-look.ts UP_FRAGMENT) for an eye so high over the layer's floor, in its `liftFeet`: not from under them nor low within them, wholly from about their tops on. Ours. */
export function toningAt(height: number): number {
  const t = Math.min(1, Math.max(0, (height - 0.35) / 0.65));
  return t * t * (3 - 2 * t);
}

/**
 * AuGLSun::SunsetColor (OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:910-944): the sun's own color, all its hue, drawn toward the air's by how dense that is. Colors 0 to 1.
 */
export function sunsetColor(sun: readonly number[], air: readonly number[], density: number): THREE.Vector3 {
  const [h, s, v] = hsv(sun);
  let span = hsv(air)[0] - h;
  if (span > 0.5) span -= 1;
  else if (span < -0.5) span += 1;
  const hue = (((h + span * density * 0.5) % 1) + 1) % 1;
  const full = Math.min(1, s * 5);
  // setHsvF: each color by how far the hue is from its own.
  const of = (at: number): number => v * (1 - full * (1 - Math.min(1, Math.max(0, Math.abs((((hue + at) % 1) * 6) - 3) - 1))));
  return new THREE.Vector3(of(1), of(2 / 3), of(1 / 3));
}
/** getHsvF: a gray's hue is -1 there. */
function hsv(c: readonly number[]): readonly [number, number, number] {
  const [r, g, b] = [c[0]!, c[1]!, c[2]!];
  const v = Math.max(r, g, b);
  const d = v - Math.min(r, g, b);
  if (d <= 0) return [-1, 0, v];
  const h = v === r ? (g - b) / d + (g < b ? 6 : 0) : v === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h / 6, d / v, v];
}

/** The clouds of one globe as things of the far group: the ball for afar, the sphere for `simple`. Their materials come with the first picture, which brings the globe's uniforms. */
class Shell {
  readonly wx: WeatherUniforms;
  /** The stars' where the eye is, of the last picture that went by this globe. */
  starlight = 0;
  private readonly sunOwn = { value: new THREE.Vector3() };
  private readonly ambient = { value: 0 };
  private readonly farFade = { value: 0 };
  private readonly farNear = { value: 1 };
  private readonly open = gapOf();
  readonly sunDisk: THREE.IUniform<number>;
  readonly sunset: THREE.Vector3;
  private readonly toOwn: THREE.Matrix3;
  private readonly turn: THREE.Quaternion;
  private readonly middle: THREE.Vector3;
  private ball: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> | null = null;
  private sphere: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> | null = null;

  constructor(
    private readonly globe: PreviewWorld['globes'][number],
    star: PreviewWorld['stars'][number],
    readonly weather: Weathered,
    noise: THREE.Data3DTexture,
    private readonly round: THREE.BufferGeometry,
    private readonly group: THREE.Group,
  ) {
    this.wx = weatherUniforms(weather, globe.radius, noise);
    this.middle = new THREE.Vector3().fromArray(globe.middle);
    this.sunDisk = { value: Math.atan(star.radius / Math.max(1, new THREE.Vector3().fromArray(star.middle).distanceTo(this.middle))) };
    this.sunset = sunsetColor(star.color.map((c) => c / 255), globe.airColor.map((c) => c / 255), globe.air);
    this.toOwn = ownTurn(globe.own);
    this.turn = new THREE.Quaternion().setFromRotationMatrix(new THREE.Matrix4().setFromMatrix3(this.toOwn.clone().transpose()));
  }

  /** `near`: the far things' near plane, null where there is no globe to go by, and nothing then to stand before a globe. */
  show(seen: GlobeSeen, as: 'ball' | 'sphere' | null, fade: number, near: number | null, view: FarView | null = null): void {
    if (this.ball) this.ball.visible = as === 'ball';
    if (this.sphere) this.sphere.visible = as === 'sphere';
    if (!as) return;
    const { u } = seen;
    this.sunOwn.value.copy(u.sunWay.value).applyMatrix3(this.toOwn);
    this.farFade.value = fade;
    this.farNear.value = near ?? 1;
    // The ball is only seen from outside.
    const from = view?.light ?? u.eye.value.clone().applyMatrix3(this.toOwn).multiplyScalar(this.globe.radius);
    this.ambient.value = as === 'sphere' ? oldAmbient(u.starlight.value, from.length() - this.globe.radius, from.clone().normalize().dot(this.sunOwn.value)) : Math.min(1, u.starlight.value);
    if (view) openBefore(this.open, view, this.wx);
    else this.open.gap.value.set(0, 0, 0);
    this.open.gapWay.value.applyQuaternion(this.turn); // on the world's axes, as the shell's corners have their way
    const mesh = as === 'ball' ? (this.ball ??= this.mesh(u, BALL_FRAGMENT, this.globe.radius)) : (this.sphere ??= this.mesh(u, SPHERE_FRAGMENT, this.globe.radius + this.weather.low));
    mesh.visible = true;
    mesh.renderOrder = seen.order;
    if (as === 'sphere') {
      // From within one sees its inner side, and hills stand before it.
      mesh.material.depthTest = near !== null;
      mesh.material.side = near !== null ? THREE.DoubleSide : THREE.FrontSide;
    }
  }

  private mesh(u: GlobeUniforms, fragmentShader: string, radius: number): THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> {
    const m = new THREE.Mesh(this.round, shellMaterial(u, this.wx, { sunOwn: this.sunOwn, sunDisk: this.sunDisk, ambient: this.ambient, farFade: this.farFade, farNear: this.farNear, ...this.open, sunsetColor: { value: fragmentShader === BALL_FRAGMENT ? FAR_SUNSET : this.sunset } }, fragmentShader));
    m.scale.setScalar(radius);
    m.position.copy(this.middle);
    m.quaternion.copy(this.turn);
    m.frustumCulled = false;
    m.raycast = () => undefined;
    this.group.add(m);
    return m;
  }

  dispose(): void {
    this.wx.texWxL.value?.dispose();
    this.ball?.material.dispose();
    this.sphere?.material.dispose();
  }
}
/** DrawGlobe's (vol:3103). */
const FAR_SUNSET = new THREE.Vector3(1, 0.55, 0.3);

/** Drawn in its place in the order like all that is far, so it isn't called transparent: three would put it after the rest. */
const shellMaterial = (u: GlobeUniforms, wx: WeatherUniforms, own: Readonly<Record<string, THREE.IUniform>>, fragmentShader: string): THREE.ShaderMaterial =>
  new THREE.ShaderMaterial({
    vertexShader: SHELL_VERTEX, fragmentShader, uniforms: { ...u, ...wx, ...own }, toneMapped: false, forceSinglePass: true, depthTest: false, depthWrite: false,
    blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
  });

/** What a pass finds of the globe the view goes by. */
interface Here {
  readonly shell: Shell;
  /** How far the ball has taken over. */
  readonly hand: number;
}
type Find = (v: FarView) => Here | null;

/** DrawShadow. The game leaves it whole until the ball covers it; as our ball lets the ground through, it goes as that one's comes. */
class ShadowPass implements FarPass {
  readonly order = PASS.shadow;
  readonly how = 'blends';
  private readonly whole = new Whole();
  readonly material: THREE.ShaderMaterial;

  constructor(private readonly find: Find) {
    this.material = passMaterial({
      fragmentShader: SHADOW_FRAGMENT, uniforms: { sunWay: { value: new THREE.Vector3() }, shadowStrength: { value: 0 } },
      blending: THREE.CustomBlending, blendSrc: THREE.DstColorFactor, blendDst: THREE.ZeroFactor,
    });
  }

  wants(v: FarView, level: PlanetLevel): boolean {
    const here = this.find(v);
    return level === 'full' && !v.wet && here !== null && here.hand < 1;
  }

  draw(renderer: THREE.WebGLRenderer, v: FarView, io: Parameters<FarPass['draw']>[2]): void {
    const { shell, hand } = this.find(v)!;
    const u = this.material.uniforms;
    Object.assign(u, io.far, shell.wx);
    u.sunWay!.value = v.sunWay;
    u.shadowStrength!.value = SHADOW_STRENGTH * (1 - hand);
    this.whole.draw(renderer, this.material, io.to);
  }

  forget(): void {}

  dispose(): void {
    this.material.dispose();
    this.whole.dispose();
  }
}

/** The clouds' light and how much they hide, and beside it two distances in whole floats. */
function lightAndDistance(wide: number, high: number, filter: THREE.MagnificationTextureFilter & THREE.MinificationTextureFilter): THREE.WebGLRenderTarget {
  const t = new THREE.WebGLRenderTarget(wide, high, { count: 2, type: THREE.HalfFloatType, minFilter: filter, magFilter: filter, generateMipmaps: false, depthBuffer: false });
  const distance = t.textures[1]!;
  distance.format = THREE.RGFormat;
  distance.type = THREE.FloatType;
  distance.minFilter = distance.magFilter = THREE.NearestFilter;
  return t;
}
const light = (wide: number, high: number, filter: THREE.MagnificationTextureFilter & THREE.MinificationTextureFilter): THREE.WebGLRenderTarget =>
  new THREE.WebGLRenderTarget(wide, high, { type: THREE.HalfFloatType, minFilter: filter, magFilter: filter, generateMipmaps: false, depthBuffer: false });

/** Everything the march keeps by the picture's size (CreateLowTargets, CreateHistTargets). */
interface Small {
  readonly wide: number;
  readonly high: number;
  /** A whole small picture, and one of a quarter of its pixels. */
  readonly march: THREE.WebGLRenderTarget;
  readonly quarter: THREE.WebGLRenderTarget;
  readonly history: readonly [THREE.WebGLRenderTarget, THREE.WebGLRenderTarget];
  readonly across: THREE.WebGLRenderTarget;
  readonly blurred: THREE.WebGLRenderTarget;
}
/** Where the picture before was seen from (m_Hist*). */
interface Before {
  readonly at: number;
  readonly of: number;
  readonly eye: THREE.Vector3;
  readonly forward: THREE.Vector3;
  readonly right: THREE.Vector3;
  readonly up: THREE.Vector3;
  readonly tan: THREE.Vector2;
}
/** Which pixel of each four is new in a picture (gridOff, vol:2867). */
const GRID = [[0, 0], [1, 1], [1, 0], [0, 1]] as const;
/** The picture before is of no use after so long, so far or such a turn (vol:2857-2861). */
const STALE_MS = 250;
const STALE_FT = 5_000;
const STALE_TURN = 0.94;

/** DrawVolume and Composite (vol:2836-2943, :1403-1435), and DrawGlare (:3045-3086). */
class MarchPass implements FarPass {
  readonly order = PASS.clouds;
  readonly how = 'blends';
  private readonly whole = new Whole();
  private readonly march: THREE.ShaderMaterial;
  private readonly temporal: THREE.ShaderMaterial;
  private readonly blur: THREE.ShaderMaterial;
  private readonly up: THREE.ShaderMaterial;
  private readonly glare: THREE.ShaderMaterial;
  private small: Small | null = null;
  private before: Before | null = null;
  /** Which of `history` was written last, and m_VolFrame. */
  private last = 0;
  private frame = 0;
  private divisor = 2;
  private readonly open = gapOf();
  /** Of this picture alone: `wants` is asked before each. */
  cover: CloudCover | null = null;

  constructor(private readonly find: Find, blue: THREE.Texture | null) {
    const grid = { marchGrid: { value: new THREE.Vector4(0, 0, 1, 0) }, marchSize: { value: new THREE.Vector2(1, 1) } };
    this.march = passMaterial({ fragmentShader: MARCH_FRAGMENT, uniforms: { ...grid, texBlue: { value: blue }, pixelAngle: { value: 0 }, frameIndex: { value: 0 }, lightTaps: { value: 3 } } });
    this.temporal = passMaterial({
      fragmentShader: TEMPORAL_FRAGMENT,
      uniforms: {
        ...grid, texFresh: { value: null }, texFreshDist: { value: null }, texHist: { value: null }, texHistDist: { value: null }, eyeShift: { value: new THREE.Vector3() }, prevF: { value: new THREE.Vector3() }, prevR: { value: new THREE.Vector3() },
        prevU: { value: new THREE.Vector3() }, prevTan: { value: new THREE.Vector2(1, 1) }, histWeight: { value: 0 },
      },
    });
    this.blur = passMaterial({ fragmentShader: BLUR_FRAGMENT, uniforms: { texCur: { value: null }, texDist: { value: null }, blurAxis: { value: new THREE.Vector2() } } });
    this.up = passMaterial({
      fragmentShader: UP_FRAGMENT, uniforms: { texCloud: { value: null }, texDist: { value: null }, fade: { value: 1 }, toning: { value: 0 }, ...this.open },
      blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
    });
    this.glare = passMaterial({
      fragmentShader: GLARE_FRAGMENT, uniforms: { texCloud: { value: null }, sunUV: { value: new THREE.Vector2() }, aspect: { value: 1 }, glareColor: { value: new THREE.Vector3() } },
      blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor,
    });
  }

  get twoPictures(): THREE.ShaderMaterial[] {
    return [this.march, this.temporal];
  }

  get materials(): THREE.Material[] {
    return [this.march, this.temporal, this.blur, this.up, this.glare];
  }

  wants(v: FarView, level: PlanetLevel): boolean {
    this.cover = null;
    const here = this.find(v);
    if (level === 'simple' || v.wet || !here || here.hand >= 1) return false;
    this.divisor = CLOUD_DIVISOR[level];
    return true;
  }

  draw(renderer: THREE.WebGLRenderer, v: FarView, io: Parameters<FarPass['draw']>[2]): void {
    const { shell, hand } = this.find(v)!;
    const small = this.fit(renderer, Math.max(1, Math.floor(io.to.width / this.divisor)), Math.max(1, Math.floor(io.to.height / this.divisor)));
    const now = performance.now();
    const b = this.before;
    const reuse = b !== null && now - b.at < STALE_MS && b.of === v.of && b.eye.distanceTo(v.eye) < STALE_FT && b.forward.dot(v.forward) > STALE_TURN && b.tan.equals(v.tanHalf);
    const [x, y] = reuse ? GRID[this.frame & 3]! : [0, 0];
    (this.march.uniforms.marchGrid!.value as THREE.Vector4).set(x, y, reuse ? 2 : 1, 0);
    (this.march.uniforms.marchSize!.value as THREE.Vector2).set(small.wide, small.high);

    const m = this.march.uniforms;
    Object.assign(m, io.far, io.air, shell.wx);
    m.pixelAngle!.value = (v.tanHalf.y * 2) / small.high;
    m.frameIndex!.value = this.frame & 0xffff;
    const fresh = reuse ? small.quarter : small.march;
    this.whole.draw(renderer, this.march, fresh);

    const old = small.history[this.last]!;
    this.last = 1 - this.last;
    const kept = small.history[this.last]!;
    const t = this.temporal.uniforms;
    Object.assign(t, io.far);
    [t.texFresh!.value, t.texFreshDist!.value] = fresh.textures;
    [t.texHist!.value, t.texHistDist!.value] = old.textures;
    t.histWeight!.value = reuse ? 1 : 0;
    if (b) {
      t.eyeShift!.value.copy(v.eye).sub(b.eye);
      t.prevF!.value.copy(b.forward);
      t.prevR!.value.copy(b.right);
      t.prevU!.value.copy(b.up);
      t.prevTan!.value.copy(b.tan);
    }
    this.whole.draw(renderer, this.temporal, kept);
    this.before = { at: now, of: v.of, eye: v.eye.clone(), forward: v.forward.clone(), right: v.right.clone(), up: v.up.clone(), tan: v.tanHalf.clone() };
    this.frame++;

    const s = this.blur.uniforms;
    s.texDist!.value = kept.textures[1];
    s.texCur!.value = kept.textures[0];
    s.blurAxis!.value.set(1, 0);
    this.whole.draw(renderer, this.blur, small.across);
    s.texCur!.value = small.across.texture;
    s.blurAxis!.value.set(0, 1);
    this.whole.draw(renderer, this.blur, small.blurred);

    const u = this.up.uniforms;
    Object.assign(u, io.far);
    u.texCloud!.value = small.blurred.texture;
    u.texDist!.value = kept.textures[1];
    u.fade!.value = 1 - hand;
    u.toning!.value = toningAt((v.eye.length() - shell.wx.wxRadius.value) / shell.wx.liftFeet.value);
    openBefore(this.open, v, shell.wx);
    this.whole.draw(renderer, this.up, io.to);
    this.cover = { light: small.blurred.texture, distance: kept.textures[1]!, share: 1 - hand, open: this.open };
    this.drawGlare(renderer, v, io, small, 1 - hand);
  }

  /** Only while the sun is in the picture and up where the eye is. `fade`: ours, or it would go out at once where the march ends. */
  private drawGlare(renderer: THREE.WebGLRenderer, v: FarView, io: Parameters<FarPass['draw']>[2], small: Small, fade: number): void {
    const ahead = v.sunWay.dot(v.forward);
    if (ahead < 0.05) return;
    const x = (v.sunWay.dot(v.right) / ahead / v.tanHalf.x) * 0.5 + 0.5;
    const y = (v.sunWay.dot(v.up) / ahead / v.tanHalf.y) * 0.5 + 0.5;
    if (x < -0.05 || x > 1.05 || y < -0.05 || y > 1.05) return;
    const rise = Math.min(1, Math.max(0, (v.sunWay.dot(v.eye.clone().normalize()) + 0.03) / 0.15));
    if (rise <= 0) return;
    const g = this.glare.uniforms;
    Object.assign(g, io.far);
    g.texCloud!.value = small.blurred.texture;
    g.sunUV!.value.set(x, y);
    g.aspect!.value = v.tanHalf.x / v.tanHalf.y;
    g.glareColor!.value.copy(v.sunColor).multiplyScalar(rise * fade);
    this.whole.draw(renderer, this.glare, io.to);
  }

  /** Throws where the card can't draw into floats: the stage then ends, and the level is `simple`, which has the spheres. */
  private fit(renderer: THREE.WebGLRenderer, wide: number, high: number): Small {
    if (this.small?.wide === wide && this.small.high === high) return this.small;
    if (!renderer.extensions.has('EXT_color_buffer_float')) throw new Error('The card has no targets of floats, which the clouds are drawn into');
    this.forget();
    return (this.small = {
      wide, high,
      march: lightAndDistance(wide, high, THREE.NearestFilter),
      quarter: lightAndDistance((wide + 1) >> 1, (high + 1) >> 1, THREE.NearestFilter),
      history: [lightAndDistance(wide, high, THREE.LinearFilter), lightAndDistance(wide, high, THREE.LinearFilter)],
      across: light(wide, high, THREE.NearestFilter),
      blurred: light(wide, high, THREE.LinearFilter),
    });
  }

  forget(): void {
    const s = this.small;
    if (s) for (const t of [s.march, s.quarter, ...s.history, s.across, s.blurred]) t.dispose();
    this.small = null;
    this.before = null;
    this.cover = null;
  }

  dispose(): void {
    this.forget();
    for (const m of [this.march, this.temporal, this.blur, this.up, this.glare]) m.dispose();
    this.whole.dispose();
  }
}

/** Draws once, into nothing, with those that write two pictures (programs.ts says why). */
export function drawTwoPictures(renderer: THREE.WebGLRenderer): void {
  const pass = new MarchPass(() => null, null);
  const whole = new Whole();
  const to = lightAndDistance(1, 1, THREE.NearestFilter);
  const was = renderer.getRenderTarget();
  try {
    for (const m of pass.twoPictures) {
      // Every picture it reads has a place, though empty: one left out would share its place with one of another kind, and the card refuses the drawing.
      Object.assign(m.uniforms, farUniforms(), { texWxL: { value: null }, texCloudNoise: { value: null } });
      whole.draw(renderer, m, to);
    }
  } finally {
    renderer.setRenderTarget(was);
    to.dispose();
    whole.dispose();
    pass.dispose();
  }
}

/** For their programs alone (programs.ts): the passes', and the ball's and the sphere's. */
export const cloudPasses = (clouds: Drawn['clouds']): THREE.Material[] => (clouds === 'new' ? [new ShadowPass(() => null).material, ...new MarchPass(() => null, null).materials] : [new FlatPass(() => null).material]);
export const cloudShells = (u: GlobeUniforms, clouds: Drawn['clouds']): THREE.Material[] => {
  const none = {} as WeatherUniforms;
  if (clouds === 'new') return [shellMaterial(u, none, {}, BALL_FRAGMENT)];
  const sphere = shellMaterial(u, none, {}, SPHERE_FRAGMENT);
  // From within, at `simple` (Shell.show).
  const within = shellMaterial(u, none, {}, SPHERE_FRAGMENT);
  within.side = THREE.DoubleSide;
  return [sphere, within];
};

/** The old clouds of the globe the view goes by (cloud-look.ts FLAT_FRAGMENT). Nothing is kept from picture to picture. */
class FlatPass implements FarPass {
  readonly order = PASS.flat;
  readonly how = 'blends';
  private readonly whole = new Whole();
  private readonly u = globeUniforms();
  private readonly open = gapOf();
  readonly material: THREE.ShaderMaterial;

  constructor(private readonly find: Find) {
    this.material = passMaterial({
      fragmentShader: FLAT_FRAGMENT,
      uniforms: { ...this.u, ...this.open, sunOwn: { value: new THREE.Vector3() }, sunDisk: { value: 0 }, sunsetColor: { value: new THREE.Vector3() }, ambient: { value: 0 }, pixelAngle: { value: 0 } },
      blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
    });
  }

  wants(v: FarView, level: PlanetLevel): boolean {
    const here = this.find(v);
    return level !== 'simple' && !v.wet && here !== null && here.shell.wx.wxRadius.value / v.eye.length() >= LEAST_SEEN;
  }

  draw(renderer: THREE.WebGLRenderer, v: FarView, io: Parameters<FarPass['draw']>[2]): void {
    const { shell } = this.find(v)!;
    const { u } = this;
    const { radius, air } = v.globe;
    const m = this.material.uniforms;
    Object.assign(m, io.far, shell.wx);
    // The haze of air-look.ts hazePass, to the same numbers.
    const height = v.light.length() - radius;
    u.eye.value.copy(v.eye).divideScalar(radius);
    u.radius.value = radius;
    u.top.value = (radius + AIR_TOP_FT) / radius;
    u.density.value = hazeDensity(air, height);
    u.air.value.fromArray(v.globe.airColor).divideScalar(255);
    u.sunWay.value.copy(v.sunWay);
    u.sunColor.value.copy(v.sunColor);
    m.sunOwn!.value.copy(v.sunWay);
    m.sunDisk!.value = shell.sunDisk.value;
    m.sunsetColor!.value.copy(shell.sunset);
    m.ambient!.value = oldAmbient(shell.starlight, height, v.light.clone().normalize().dot(v.sunWay));
    m.pixelAngle!.value = (v.tanHalf.y * 2) / io.to.height;
    openBefore(this.open, v, shell.wx);
    this.whole.draw(renderer, this.material, io.to);
  }

  forget(): void {}

  dispose(): void {
    this.material.dispose();
    this.whole.dispose();
  }
}

class WorldsClouds implements Clouds {
  readonly group = new THREE.Group();
  readonly passes: readonly FarPass[];
  readonly blue: THREE.Texture;
  private readonly noise: THREE.Data3DTexture;
  private readonly march: MarchPass;
  /** By the globes' places; null for one without clouds. */
  private readonly shells: readonly (Shell | null)[];
  private readonly round = new THREE.SphereGeometry(1, 128, 64);
  /** Those of the last `follow`. */
  private kind: Drawn['clouds'] = 'old';

  constructor(world: PreviewWorld, made: CloudsMade) {
    this.group.name = 'clouds';
    const { cloud, blue } = noisePictures(made);
    this.noise = cloud;
    this.blue = blue;
    this.shells = world.globes.map((g, i) => {
      const w = made.weather[i];
      return w ? new Shell(g, world.stars[g.star]!, w, cloud, this.round, this.group) : null;
    });
    const find = (clouds: Drawn['clouds']): Find => (v) => {
      const shell = this.kind === clouds ? this.shells[v.of] : null;
      return shell ? { shell, hand: handOver(v.eye.length()) } : null;
    };
    this.passes = [new ShadowPass(find('new')), (this.march = new MarchPass(find('new'), blue)), new FlatPass(find('old'))];
  }

  get cover(): CloudCover | null {
    return this.march.cover;
  }

  follow(moment: number, globes: readonly GlobeSeen[], view: FarView | null, { planets: level, clouds }: Drawn): void {
    if (clouds !== this.kind && clouds === 'old') this.march.forget();
    this.kind = clouds;
    this.shells.forEach((shell, i) => {
      const seen = globes[i];
      if (!shell || !seen) return;
      drift(shell.wx, shell.weather, moment);
      const radius = shell.wx.wxRadius.value;
      const here = view?.of === i;
      if (here) shell.starlight = seen.u.starlight.value;
      // From under the sea none is seen.
      if (view?.wet || radius / Math.max(1, seen.away) < LEAST_SEEN) return shell.show(seen, null, 0, null);
      if (level === 'simple' || clouds === 'old') return shell.show(seen, here && level !== 'simple' ? null : 'sphere', 1, view?.near ?? null, here ? view : null);
      // Where the passes draw the clouds, the ball is there as far as it has taken over.
      const fade = here ? handOver(seen.away) : 1;
      shell.show(seen, fade > 0 ? 'ball' : null, fade, view?.near ?? null);
    });
  }

  dispose(): void {
    for (const s of this.shells) s?.dispose();
    for (const p of this.passes) p.dispose();
    this.group.clear();
    this.round.dispose();
    this.noise.dispose();
    this.blue.dispose();
  }
}

const cloudsOf = (world: PreviewWorld, made: CloudsMade): Clouds => new WorldsClouds(world, made);
