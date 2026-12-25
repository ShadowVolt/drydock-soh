// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Space round the ship in Preview, as the game draws it: the baked sky (sky-bake.ts), the near stars, the sun, and the gas of a nebula over
// all of them. Cites are OpenShoresMain@063e763.
//
// It has ways and no places: it goes with the eye and never comes nearer, and is as far as an empty picture is deep. `turn` turns the stars as the ship turns under them. **It is drawn first of all,** before the globes, which stand before it
// (flying.ts, far and near). The two stars of Preview's world are here as well, each where it stands and as large as it looks from there.
//
// Made once for a page, when the stars are first seen, and kept: Preview ends and begins again with the same sky. Nothing of it is done while only the day is seen.
import * as THREE from 'three';
import type { SkyAnswer, SkyAsk, SkyMade } from '../../shared/sky-protocol';
import { buildPrograms, drawnIn } from '../view/build-programs';
import { pictureOf, SkyBake } from './sky-bake';

type Rgb = readonly [number, number, number];

/** It comes up over this long once it is drawn (NEB_BAKE_FADE_MS, src/lib/atom/core/auNebula.cpp:30). */
const FADE_MS = 1000;

const FAR = `
/** A way, seen from the eye, at the far plane exactly. */
vec4 far(vec3 way) {
  vec4 at = projectionMatrix * vec4(mat3(modelViewMatrix) * way, 1.);
  return vec4(at.xy, at.w, at.w);
}
`;

const look = (vertexShader: string, fragmentShader: string, uniforms: Record<string, THREE.IUniform>, o: THREE.ShaderMaterialParameters): THREE.ShaderMaterial =>
  // Not `transparent`, though they are added up: three draws those that are after the ship, and the globes have to come between.
  new THREE.ShaderMaterial({ vertexShader: FAR + vertexShader, fragmentShader, uniforms, depthWrite: false, depthFunc: THREE.LessEqualDepth, toneMapped: false, ...o });
const ADDED = { blending: THREE.CustomBlending, blendSrc: THREE.SrcAlphaFactor, blendDst: THREE.OneFactor } as const;

/** The sky as three objects to draw, and what they are made of. */
class SkyDrawn {
  readonly group = new THREE.Group();
  private readonly shows = { value: 0 };
  /** The day hides the stars (dasector.cpp:629-634): 1 for none of it. */
  opacity = 1;
  private shownAt = 0;
  private readonly bake: SkyBake;
  private readonly baked: THREE.Object3D[] = [];
  private readonly size = { value: 1 };
  private readonly stars = { value: 1 };

  constructor(m: SkyMade) {
    this.bake = new SkyBake(m);
    const stars = new THREE.Group();
    // A way in the system is one in the galaxy turned by the system's turn (dasector.cpp:607-626, tmodel); the ship lies along the system's axes.
    stars.quaternion.setFromEuler(new THREE.Euler(...m.turned, 'XYZ')).invert();
    stars.add(this.box(this.bake.cube.texture, { blending: THREE.NoBlending }, -100), this.near(m));
    this.group.add(stars);
    if (this.bake.gas) {
      // VolCloudUp.f.glsl and auvolclouds.cpp:1424: its light, and what is behind it by what it lets through.
      this.group.add(this.box(this.bake.gas.texture, { blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor }, -70));
    }
  }

  /** What is drawn to make it. */
  get making(): readonly THREE.Object3D[] {
    return this.bake.drawn;
  }

  /** The baked stars all round, for the warp tunnel; null until they are there. */
  get cube(): THREE.CubeTexture | null {
    return this.bake.done ? this.bake.cube.texture : null;
  }

  /** Before each picture that shows it. */
  next(renderer: THREE.WebGLRenderer, now: number): void {
    this.size.value = renderer.getPixelRatio();
    if (!this.bake.done) {
      this.bake.step(renderer, now);
      this.shownAt = now;
    }
    this.shows.value = this.bake.done ? Math.min(1, (now - this.shownAt) / FADE_MS) * this.opacity : 0;
    this.stars.value = this.opacity;
    for (const b of this.baked) b.visible = this.shows.value > 0;
  }

  /** A cube map all round (SkyBox.glsl). */
  private box(tex: THREE.Texture, o: THREE.ShaderMaterialParameters, order: number): THREE.Mesh {
    const box = new THREE.Mesh(
      new THREE.BoxGeometry(2, 2, 2),
      look(
        `varying vec3 way;
void main() { way = position; gl_Position = far(position); }`,
        `uniform samplerCube tex;
uniform float shows;
varying vec3 way;
void main() { gl_FragColor = textureCube(tex, way) * shows; }`,
        { tex: { value: tex }, shows: this.shows },
        { side: THREE.BackSide, ...o },
      ),
    );
    box.frustumCulled = false;
    box.renderOrder = order;
    box.visible = false;
    this.baked.push(box);
    return box;
  }

  /** The systems near by, as sprites of so many pixels however near one is to the ship (dasector.cpp:955-1035, NearStar.glsl). */
  private near(m: SkyMade): THREE.Points {
    const g = new THREE.BufferGeometry();
    const all = new THREE.InterleavedBuffer(m.near, 4);
    g.setAttribute('position', new THREE.InterleavedBufferAttribute(all, 3, 0));
    g.setAttribute('across', new THREE.InterleavedBufferAttribute(all, 1, 3));
    const points = new THREE.Points(
      g,
      look(
        `attribute float across;
uniform float size;
void main() { gl_Position = far(position); gl_PointSize = across * size; }`,
        `uniform sampler2D tex;
uniform float stars;
void main() { gl_FragColor = texture2D(tex, gl_PointCoord) * vec4(1., 1., 1., stars); }`,
        { tex: { value: pictureOf(m.pictures.star, { small: true }) }, size: this.size, stars: this.stars },
        ADDED,
      ),
    );
    points.frustumCulled = false;
    points.renderOrder = -90;
    return points;
  }
}

/** A star of the world: the sun of its system from near by (DaStar::RenderSun, src/lib/atom/entities/celestial/dastar.cpp:2382-2582): a glow that faces the eye, four pictures of its corona on three planes each, its ball, and two shells over that. */
class Sun {
  readonly group = new THREE.Group();
  private readonly at = { value: new THREE.Vector3(0, 0, 1) };
  /** Its radius by its distance: the ball at length 1. */
  private readonly radius = { value: 0.1 };
  /** The color of the light, with twice the saturation as all is added up (SunColor, :6226-6257). */
  private readonly color = { value: new THREE.Vector3() };
  private readonly dark = { value: 1 };
  private readonly size = { value: 1 };
  /** From far off it is one of the near stars. */
  private readonly point: THREE.Points;
  /** Turns about the ball's z, by the clock. */
  private readonly turns = [0, 1, 2, 3].map(() => ({ value: 0 }));

  constructor(m: SkyMade) {
    this.point = new THREE.Points(
      new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(new Float32Array(3), 3)),
      look(
        `uniform vec3 at;
uniform float size;
void main() { gl_Position = far(at); gl_PointSize = size; }`,
        `uniform sampler2D tex;
uniform float dark;
void main() { gl_FragColor = texture2D(tex, gl_PointCoord) * vec4(1., 1., 1., dark); }`,
        { at: this.at, size: this.size, dark: this.dark, tex: { value: pictureOf(m.pictures.star, { small: true }) } },
        ADDED,
      ),
    );
    this.point.frustumCulled = false;
    this.point.renderOrder = -90;
    // Eight corners, as wide as the picture (:2611-2639).
    const disk = new THREE.CircleGeometry(1 / Math.cos(Math.PI / 8), 8, Math.PI / 8);
    this.add(disk, `gl_Position = far(at + (vec3(modelViewMatrix[0][0], modelViewMatrix[1][0], modelViewMatrix[2][0]) * position.x + vec3(modelViewMatrix[0][1], modelViewMatrix[1][1], modelViewMatrix[2][1]) * position.y) * (2.5 * radius));`, m.pictures.sunGlow, 1);
    m.corona.forEach((name, i) => {
      for (const p of ['position', 'vec3(0., position.y, -position.x)', 'vec3(position.y, 0., -position.x)'])
        this.add(disk, `vec3 p = ${p}; gl_Position = far(at + vec3(spun(p.xy, turn), p.z) * (1.15 * radius));`, m.pictures[name], 0.8 * 0.5, this.turns[i]);
    });
    const ball = new THREE.SphereGeometry(1, 64, 32);
    const flat = { value: 0 };
    this.ball(ball, 'p', 1, m.pictures.noise, flat, { blending: THREE.NoBlending });
    // About x by a third of a turn, and by a half and a hair larger.
    this.ball(ball, 'vec3(p.x, -.5 * p.y - .8660254 * p.z, .8660254 * p.y - .5 * p.z)', 1, m.pictures.noise, this.turns[0]!, ADDED);
    this.ball(ball, 'vec3(p.x, -p.y, -p.z)', 1.01, m.pictures.noise, this.turns[1]!, ADDED);
    this.group.add(this.point);
  }

  /** From the start of a run: its color, 0 to 1. */
  paint(light: Rgb): void {
    const c = new THREE.Color(...light);
    const hsv = { h: 0, s: 0, v: Math.max(...light) };
    if (hsv.v <= 0) return;
    hsv.s = 1 - Math.min(...light) / hsv.v;
    const s = Math.min(0.99, hsv.s * 2);
    const more = hsv.s > 0 ? s / hsv.s : 0;
    this.color.value.set(c.r, c.g, c.b).multiplyScalar(1 / hsv.v).addScalar(-1).multiplyScalar(more).addScalar(1);
  }

  /** `way` to it, of length 1; `dark`: how much of the stars the day leaves. */
  set(way: THREE.Vector3, radius: number, dark: number): void {
    this.at.value.copy(way);
    this.radius.value = Math.min(radius, INSIDE);
    this.dark.value = dark;
    this.point.visible = radius < FAR_STAR;
    this.group.visible = radius >= FAR_STAR || dark > 0;
  }

  next(now: number, pixelRatio: number): void {
    this.size.value = pixelRatio * NEXT_SYSTEM_PX;
    [30, -45, 60, -90].forEach((s, i) => (this.turns[i]!.value = ((now / 1000 / s) % 1) * 2 * Math.PI));
  }

  private readonly pictures = new Map<ImageBitmap, THREE.Texture>();
  private picture(b: ImageBitmap, wrap?: THREE.Wrapping): THREE.Texture {
    let t = this.pictures.get(b);
    if (!t) this.pictures.set(b, (t = pictureOf(b, wrap === undefined ? {} : { wrap })));
    return t;
  }

  private add(g: THREE.BufferGeometry, main: string, picture: ImageBitmap, level: number, turn: THREE.IUniform = { value: 0 }): void {
    this.put(
      g,
      `uniform vec3 at;
uniform float radius;
uniform float turn;
varying vec2 vUv;
${SPUN}
void main() { vUv = position.xy * .5 + .5; ${main} }`,
      `uniform sampler2D tex;
uniform vec3 color;
varying vec2 vUv;
void main() { gl_FragColor = vec4(texture2D(tex, vUv).rgb * color * ${level.toFixed(3)}, 1.); }`,
      this.picture(picture),
      turn,
      { ...ADDED, side: THREE.DoubleSide },
    );
  }

  /** A ball in the noise picture, laid twice round it, the second time mirrored (:3258-3272). */
  private ball(g: THREE.BufferGeometry, turned: string, scale: number, picture: ImageBitmap, turn: THREE.IUniform, o: THREE.ShaderMaterialParameters): void {
    this.put(
      g,
      `uniform vec3 at;
uniform float radius;
uniform float turn;
varying vec3 on;
${SPUN}
void main() { on = position; vec3 p = position; p = ${turned}; p = vec3(spun(p.xy, turn), p.z); gl_Position = far(at + p * (${scale.toFixed(3)} * radius)); }`,
      `uniform sampler2D tex;
uniform vec3 color;
varying vec3 on;
void main() {
  vec3 n = normalize(on);
  vec2 uv = vec2(atan(n.y, n.x) / 3.14159265 + 1., asin(clamp(n.z, -1., 1.)) / 3.14159265 + .5);
  gl_FragColor = vec4(texture2D(tex, uv).rgb * color * .8, 1.);
}`,
      this.picture(picture, THREE.MirroredRepeatWrapping),
      turn,
      o,
    );
  }

  private put(g: THREE.BufferGeometry, vertex: string, fragment: string, tex: THREE.Texture, turn: THREE.IUniform, o: THREE.ShaderMaterialParameters): void {
    const mesh = new THREE.Mesh(g, look(vertex, fragment, { at: this.at, radius: this.radius, color: this.color, tex: { value: tex }, turn }, o));
    mesh.frustumCulled = false;
    mesh.renderOrder = -89 + this.group.children.length;
    this.group.add(mesh);
  }
}
/** One flies through a star here: its ball stays round the eye's front then. */
const INSIDE = 0.98;
/** Smaller than this, by its radius over its distance, a star is a point too: some 4 pixels. */
const FAR_STAR = 0.004;
/** The size of a system one parsec off (nearStars, worker/sky/shapes.ts), in pixels. */
const NEXT_SYSTEM_PX = 15.6;
const SPUN = 'vec2 spun(vec2 v, float a) { return vec2(cos(a) * v.x - sin(a) * v.y, sin(a) * v.x + cos(a) * v.y); }';

/** What this page has of the sky; the graphics card's part of it goes with the page. */
let kept: { readonly sky: SkyDrawn; readonly suns: readonly Sun[]; readonly starlight: number } | null = null;
let asked = false;
/** The same, made and not yet drawn: its shaders are being built (Sky.prepare). */
let coming: { readonly sky: SkyDrawn; readonly suns: readonly Sun[]; readonly starlight: number } | null = null;
let building = false;

/** The light of the stars at the place this page's sky shows (PreviewChoices.starlight); null until that sky is made. */
export const starlight = (): number | null => kept?.starlight ?? null;

/** The card started over: the baked stars were on it alone, so the next run makes them again. */
function forget(): void {
  if (coming) {
    coming = null;
    asked = false;
  }
  if (!kept) return; // still on its way, and then nothing of it is on the card
  for (const s of [kept.sky, ...kept.suns]) s.group.removeFromParent();
  kept = null;
  asked = false;
}
let watched: HTMLCanvasElement | null = null;
/** For the page's life: the card may start over between two runs as well. */
function watchCard(canvas: HTMLCanvasElement): void {
  if (watched === canvas) return;
  watched?.removeEventListener('webglcontextrestored', forget);
  watched = canvas;
  canvas.addEventListener('webglcontextrestored', forget);
}

/** Asks a worker for the numbers of the sky at `place`. */
function ask(place: number): Promise<SkyMade> {
  return new Promise((made, failed) => {
    const worker = new Worker(new URL('../../worker/sky-worker.ts', import.meta.url), { type: 'module', name: 'sky' });
    const end = (say: () => void): void => {
      worker.terminate();
      say();
    };
    worker.addEventListener('message', ({ data }: MessageEvent<SkyAnswer>) => end(() => ('made' in data ? made(data.made) : failed(new Error(data.failed)))));
    worker.addEventListener('error', (e) => end(() => failed(new Error(e.message || "the sky's worker couldn't be started"))));
    worker.postMessage({ place } satisfies SkyAsk);
  });
}

/** A star as it is seen now: the way to it on the world's axes, of length 1, and its radius by its distance. */
export interface SeenStar {
  readonly way: THREE.Vector3;
  readonly radius: number;
  /** 0 to 1. */
  readonly color: Rgb;
}

/** The world has so many. */
const STARS = 2;

export class Sky {
  readonly group = new THREE.Group();
  /** All of it, on the world's axes. */
  private readonly turned = new THREE.Group();
  /** Draws nothing: it is there to be called before each picture that shows space. */
  private readonly watch = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial());
  private seen: readonly SeenStar[] = [];
  private dark = 1;

  constructor(private readonly place: () => Promise<number>) {
    this.group.visible = false;
    this.watch.geometry.setAttribute('position', new THREE.BufferAttribute(new Float32Array(3), 3));
    this.watch.geometry.setDrawRange(0, 0);
    this.watch.frustumCulled = false;
    this.watch.renderOrder = -101;
    this.watch.onBeforeRender = (renderer) => {
      const now = performance.now();
      watchCard(renderer.domElement);
      // Baking them takes the card some seconds, and waits until they are seen.
      if (this.dark > 0) kept?.sky.next(renderer, now);
      kept?.suns.forEach((s) => s.next(now, renderer.getPixelRatio()));
    };
    this.group.add(this.watch, this.turned);
    this.take();
  }

  /** This run has seen to it that the sky is asked for: once, as `show` comes with every picture. */
  private tried = false;

  /** The baked stars, for the warp tunnel; null until they are there. */
  get cube(): THREE.CubeTexture | null {
    return kept?.sky.cube ?? null;
  }

  /** Whether the sky is seen, which it isn't from under water, and how much of its stars the day leaves, 0 to 1. The first time, it is made. */
  show(on: boolean, dark: number): void {
    this.group.visible = on;
    this.dark = dark;
    if (kept) {
      kept.sky.opacity = dark;
      kept.sky.group.visible = dark > 0;
    }
    this.take();
    if (!on || this.tried) return;
    this.tried = true;
    if (asked) return;
    asked = true;
    this.place()
      .then(ask)
      .then((m) => {
        coming = { sky: new SkyDrawn(m), suns: Array.from({ length: STARS }, () => new Sun(m)), starlight: m.starlight };
      })
      .catch((e: unknown) => {
        asked = false; // the next run asks again
        console.error('The sky could not be made', e); // space is dark then, and all else goes on
      });
  }

  /** Before each picture: once the sky is made, its shaders are built while the pictures go on, and it comes up when they are there. `target`: it is drawn into one. */
  prepare(renderer: THREE.WebGLRenderer, camera: THREE.Camera, target: boolean): void {
    const made = coming;
    if (!made || building) return;
    building = true;
    watchCard(renderer.domElement);
    const among = new THREE.Scene();
    buildPrograms(renderer, camera, [
      ...[made.sky.group, ...made.suns.map((s) => s.group)].flatMap(drawnIn).map((what) => ({ what, target, among })),
      ...made.sky.making.map((what) => ({ what, target: true, among })),
    ])
      .catch((e: unknown) => console.error("The sky's shaders could not be built ahead", e)) // each is built at its first drawing then
      .finally(() => {
        building = false;
        if (coming !== made) return; // the card started over
        coming = null;
        kept = made;
      });
  }

  /** How the world's axes lie in the picture, and its stars. Each picture. */
  stars(turn: THREE.Quaternion, seen: readonly SeenStar[]): void {
    this.turned.quaternion.copy(turn);
    const other = seen.length !== this.seen.length || seen.some((s, i) => s.color !== this.seen[i]!.color);
    this.seen = seen;
    if (other) this.paint();
    kept?.suns.forEach((sun, i) => {
      const s = seen[i];
      if (s) sun.set(s.way, s.radius, this.dark);
      else sun.group.visible = false;
    });
  }

  private paint(): void {
    this.seen.forEach((s, i) => kept?.suns[i]?.paint(s.color));
  }

  /** Puts what is made into the group of this run. */
  private take(): void {
    if (!kept || kept.sky.group.parent === this.turned) return;
    this.turned.add(kept.sky.group, ...kept.suns.map((s) => s.group));
    this.paint();
  }

  /** The end of the run. The sky itself is kept for the next. */
  dispose(): void {
    if (kept) this.turned.remove(kept.sky.group, ...kept.suns.map((s) => s.group));
    this.watch.geometry.dispose();
    this.watch.material.dispose();
  }
}
