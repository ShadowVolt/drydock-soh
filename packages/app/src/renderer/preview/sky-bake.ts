// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// Draws the sky of a place into a cube map, once, in pieces small enough that no picture of the ship waits for it: the game's own way
// (auNebula::ContinueSkyBox, OpenShoresMain@063e763 src/lib/atom/core/auNebula.cpp:1949-2110; its shaders are in src/lib/graphics/resources/shaders).
// Cites are OpenShoresMain@063e763.
//
// **The cube has 8 bits a channel because the game's has.** All is added up in it, and most of what is added is one to three steps of 255, or less than
// one and so nothing. That rounding, done by the graphics card, is part of how the sky looks: a cube of finer steps would be another sky.
import * as THREE from 'three';
import type { SkyMade } from '../../shared/sky-protocol';
import { cosineBetween, GALAXY } from '../../worker/sky/place';
import { NOISE, PER_PARTICLE, VOLUME } from '../../worker/sky/shapes';
import { VIEW_COLOURS } from '../theme';

/** Pixels a side (AuGlobal::SkyBoxPaneSize, src/lib/global/core/auglobal.cpp:281-284). */
const PANE = 1024;
/** The gas is soft: half as many do. */
const GAS_PANE = 512;
/** The most stars or particles that go to the card at once. */
const CLOUDS_AT_ONCE = 4096;
const PARTICLES_AT_ONCE = 16_384;
/** The volume goes in strips, this many a face. */
const STRIPS = 16;
/** A picture may be late by this much, in ms, before less is done for the next. */
const SLOW_MS = 40;
const FAST_MS = 22;

/** Ways of the six faces, as cube maps have them: right, up and to the eye, which are the rows of a view. */
const FACES = [
  [[0, 0, -1], [0, -1, 0], [-1, 0, 0]],
  [[0, 0, 1], [0, -1, 0], [1, 0, 0]],
  [[1, 0, 0], [0, 0, 1], [0, -1, 0]],
  [[1, 0, 0], [0, 0, -1], [0, 1, 0]],
  [[1, 0, 0], [0, -1, 0], [0, 0, -1]],
  [[-1, 0, 0], [0, -1, 0], [0, 0, 1]],
] as const;

const HEAD = `precision highp float;
uniform mat3 face;
/** A quarter turn wide. Near is half of the .1 the game asks for: its depth goes from 0 to 1 and the card's from -1. */
vec4 seen(vec3 p) {
  const float n = .05, f = 100000.;
  return vec4(p.xy, (f + n) / (n - f) * p.z + 2. * f * n / (n - f), -p.z);
}
`;
const PICTURE = `precision highp float;
uniform sampler2D tex;
`;

const add = { blending: THREE.CustomBlending, blendSrc: THREE.SrcAlphaFactor, blendDst: THREE.OneFactor, blendEquation: THREE.AddEquation } as const;

function material(vertexShader: string, fragmentShader: string, uniforms: Record<string, THREE.IUniform>, blending: THREE.ShaderMaterialParameters = add): THREE.RawShaderMaterial {
  return new THREE.RawShaderMaterial({ glslVersion: THREE.GLSL3, vertexShader, fragmentShader, uniforms, depthTest: false, depthWrite: false, transparent: true, side: THREE.DoubleSide, toneMapped: false, ...blending });
}

/** A picture as the game has it on the card (AuGLEffects::CreateTextureFromBitmap): no colors changed, and smaller ones of it only when asked for. */
export function pictureOf(image: ImageBitmap, o: { small?: boolean; wrap?: THREE.Wrapping } = {}): THREE.Texture {
  const t = new THREE.Texture(image);
  t.flipY = false; // it was turned over as it was read
  t.premultiplyAlpha = false;
  t.colorSpace = THREE.NoColorSpace;
  t.generateMipmaps = o.small === true;
  t.minFilter = o.small ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
  t.wrapS = t.wrapT = o.wrap ?? THREE.ClampToEdgeWrapping;
  t.needsUpdate = true;
  return t;
}

/** A square of two triangles, its corners -1 and 1. */
function square(): THREE.BufferAttribute {
  return new THREE.BufferAttribute(new Float32Array([-1, -1, -1, 1, 1, 1, 1, 1, 1, -1, -1, -1]), 2);
}

type Step = (face: number) => { readonly what: THREE.Object3D; readonly strip?: number };

export class SkyBake {
  readonly cube = new THREE.WebGLCubeRenderTarget(PANE, { generateMipmaps: false, minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false, colorSpace: THREE.NoColorSpace });
  /** The gas round the ship, its light and in the fourth how much it hides; null where there is none. */
  readonly gas: THREE.WebGLCubeRenderTarget | null;
  /** All of it is drawn. */
  done = false;

  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.Camera();
  private readonly face = new THREE.Matrix3();
  /** What is drawn on each face, in this order; each a piece. */
  private readonly steps: Step[] = [];
  private readonly gasStep: THREE.Object3D | null = null;
  private at = { face: 0, step: 0 };
  private pieces = 2;
  private last = 0;
  private quickest = Infinity;
  private readonly drop: { dispose(): void }[] = [];

  constructor(m: SkyMade) {
    const face = { value: this.face };
    const dot = this.keep(pictureOf(m.pictures.dot));
    this.stars(m, face, dot);
    this.clouds(m, face);
    if (m.nebula) {
      this.particles(m.nebula, face, m);
      this.volume(m.nebula, face);
    }
    this.gas = m.gas && new THREE.WebGLCubeRenderTarget(GAS_PANE, { type: THREE.HalfFloatType, generateMipmaps: false, magFilter: THREE.LinearFilter, minFilter: THREE.LinearFilter, depthBuffer: false, colorSpace: THREE.NoColorSpace });
    if (m.gas) this.gasStep = this.gasOf(m.gas, face);
    this.scene.matrixWorldAutoUpdate = false;
  }

  /** All that is drawn on the faces, for their programs. */
  get drawn(): readonly THREE.Object3D[] {
    return [...new Set([...this.steps.map((s) => s(0).what), ...(this.gasStep ? [this.gasStep] : [])].flatMap((x) => x ?? []))];
  }

  /** One picture's share of the work. It may be called while a picture is being drawn: all of the renderer it changes is put back. */
  step(renderer: THREE.WebGLRenderer, now: number): void {
    if (this.done) return;
    // As the game does: less when the pictures come slowly, more when they come fast (:1965-1980).
    if (this.last > 0) {
      const period = now - this.last;
      this.quickest = Math.min(this.quickest, period);
      if (period > Math.max(2 * this.quickest, SLOW_MS)) this.pieces = Math.max(1, Math.floor(this.pieces / 2));
      else if (period < Math.max(1.5 * this.quickest, FAST_MS)) this.pieces = Math.min(16, this.pieces + 1);
    }
    this.last = now;

    const before = { target: renderer.getRenderTarget(), face: renderer.getActiveCubeFace(), mip: renderer.getActiveMipmapLevel(), autoClear: renderer.autoClear, color: renderer.getClearColor(new THREE.Color()), alpha: renderer.getClearAlpha() };
    renderer.autoClear = false;
    try {
      for (let i = 0; i < this.pieces && !this.done; i++) this.piece(renderer);
    } finally {
      renderer.autoClear = before.autoClear;
      renderer.setClearColor(before.color, before.alpha);
      renderer.setRenderTarget(before.target, before.face, before.mip);
    }
  }

  private piece(renderer: THREE.WebGLRenderer): void {
    const { face, step } = this.at;
    this.face.set(...(FACES[face]!.flat() as unknown as Parameters<THREE.Matrix3['set']>));
    const last = step === this.steps.length;
    if (last) {
      if (this.gas && this.gasStep) this.draw(renderer, this.gas, face, this.gasStep);
      this.at = { face: face + 1, step: 0 };
      if (face < 5) return;
      // The smaller pictures of it, which three makes after a drawing: this one draws nothing.
      this.cube.texture.generateMipmaps = true;
      this.draw(renderer, this.cube, 5, null);
      this.done = true;
      this.free();
      return;
    }
    const { what, strip } = this.steps[step]!(face);
    this.cube.scissorTest = strip !== undefined;
    if (strip !== undefined) this.cube.scissor.set(0, (strip * PANE) / STRIPS, PANE, PANE / STRIPS);
    if (step === 0) {
      renderer.setClearColor(VIEW_COLOURS.black, 1);
      renderer.setRenderTarget(this.cube, face);
      renderer.clear(true, false, false);
    }
    this.draw(renderer, this.cube, face, what);
    this.at.step++;
  }

  private draw(renderer: THREE.WebGLRenderer, to: THREE.WebGLCubeRenderTarget, face: number, what: THREE.Object3D | null): void {
    this.scene.clear();
    if (what) {
      // Else three measures all its points first, for an order that one thing alone doesn't need.
      (what as THREE.Mesh | THREE.Points).geometry.boundingSphere ??= new THREE.Sphere();
      this.scene.add(what);
    }
    renderer.setRenderTarget(to, face);
    renderer.render(this.scene, this.camera);
  }

  private keep<T extends { dispose(): void }>(t: T): T {
    this.drop.push(t);
    return t;
  }

  private mesh(g: THREE.BufferGeometry, m: THREE.Material): THREE.Mesh {
    const mesh = new THREE.Mesh(this.keep(g), this.keep(m));
    mesh.frustumCulled = false;
    return mesh;
  }

  /** auNebula::RenderStars (auNebula.cpp:1634-1760), FarStar and GalaxyStar.glsl. */
  private stars(m: SkyMade, face: THREE.IUniform, dot: THREE.Texture): void {
    const scale = PANE / 2048;
    // A point under a pixel is a pixel, in the game's OpenGL too.
    const far = material(
      `${HEAD}uniform float size;
in vec3 position;
void main() {
  gl_Position = seen(face * position);
  gl_PointSize = max(1., clamp(size / (.15 * length(position)), 0., size));
}`,
      `${PICTURE}out vec4 color;
void main() { color = texture(tex, gl_PointCoord); }`,
      { face, tex: { value: dot }, size: { value: scale * scale * 1.5 } },
    );
    // How far the eye is from the galaxy's middle, and how far from there the stars are at their dimmest and brightest.
    const out = Math.hypot(...m.at);
    const reach = cosineBetween(GALAXY.coreRadiusPc / 10, GALAXY.radiusPc / 10, Math.hypot(m.at[0], m.at[1]) / out);
    const galaxy = material(
      `${HEAD}uniform float size;
uniform vec2 depths;
uniform vec4 ranges;
in vec3 position;
out vec2 alphaInt;
void main() {
  float dist = length(position);
  float depthRatio = 1. - (dist - depths.y) / (depths.x - depths.y);
  alphaInt.x = clamp(depthRatio, ranges.z, ranges.w);
  alphaInt.y = clamp(depthRatio, ranges.x, ranges.y);
  gl_Position = seen(face * position);
  gl_PointSize = max(1., clamp(size / (.25 * dist), 0., size));
}`,
      `${PICTURE}in vec2 alphaInt;
out vec4 color;
void main() { color = texture(tex, gl_PointCoord) * vec4(alphaInt.yyy, alphaInt.x); }`,
      { face, tex: { value: dot }, size: { value: scale * 4 }, depths: { value: new THREE.Vector2(out + reach, out - reach) }, ranges: { value: new THREE.Vector4(0.05, 0.4 * scale * scale, 0.25, 0.5 / (scale * scale)) } },
    );
    for (const [at, look] of [[m.far, far], [m.galaxy, galaxy]] as const) {
      const g = this.keep(new THREE.BufferGeometry());
      g.setAttribute('position', new THREE.BufferAttribute(at, 3));
      const points = new THREE.Points(g, this.keep(look));
      points.frustumCulled = false;
      this.steps.push(() => ({ what: points }));
    }
  }

  /** A soft cloud two sectors wide at each star of the galaxy, square to the eye (auNebula::MakeGalaxyCloudVAO, auNebula.cpp:2112-2165; GalaxyCloud.glsl). */
  private clouds(m: SkyMade, face: THREE.IUniform): void {
    const look = material(
      `${HEAD}in vec2 corner;
in vec3 star;
out vec3 at;
void main() {
  vec3 n = normalize(-star);
  vec3 right = normalize(cross(abs(n.x) < 1. / 64. && abs(n.y) < 1. / 64. ? vec3(0., 1., 0.) : vec3(0., 0., 1.), n));
  vec3 up = normalize(cross(n, right));
  vec3 p = star + right * corner.x + up * corner.y;
  at = vec3(corner * .5 + .5, 1. - clamp(length(p) / 10., 0., .875));
  gl_Position = seen(face * p);
}`,
      `${PICTURE}uniform vec3 galaxy;
in vec3 at;
out vec4 color;
void main() { color = texture(tex, at.xy) * vec4(galaxy, at.z); }`,
      { face, tex: { value: this.keep(pictureOf(m.pictures.smoke)) }, galaxy: { value: new THREE.Vector3(...GALAXY.color) } },
    );
    this.inPieces(m.galaxy, 3, CLOUDS_AT_ONCE, look, [['star', 3, 0]]);
  }

  /** auNebula::RenderNebulaRange (auNebula.cpp:2167-2210) and Nebula.glsl. The picture has no smaller ones of itself, so of a far particle a few of its points are seen: the grain. */
  private particles(n: NonNullable<SkyMade['nebula']>, face: THREE.IUniform, m: SkyMade): void {
    const look = material(
      `${HEAD}uniform vec3 way;
in vec2 corner;
in vec3 at;
in vec3 tint;
out vec2 uv;
out vec3 lit;
void main() {
  uv = corner * .5 + .5;
  lit = tint;
  gl_Position = seen(face * (at + way) + vec3(corner * (4. / 300.), 0.));
}`,
      `${PICTURE}in vec2 uv;
in vec3 lit;
out vec4 color;
void main() { color = texture(tex, uv) * vec4(lit, 1.); }`,
      { face, tex: { value: this.keep(pictureOf(m.pictures.rock, { wrap: THREE.RepeatWrapping })) }, way: { value: new THREE.Vector3(...n.way) } },
    );
    this.inPieces(n.particles, PER_PARTICLE, PARTICLES_AT_ONCE, look, [['at', 3, 0], ['tint', 3, 3]]);
  }

  private inPieces(data: Float32Array, each: number, atOnce: number, look: THREE.Material, parts: readonly (readonly [name: string, size: number, from: number])[]): void {
    const corner = square();
    for (let i = 0; i < data.length; i += atOnce * each) {
      const some = new THREE.InstancedInterleavedBuffer(data.subarray(i, i + atOnce * each), each);
      const g = new THREE.InstancedBufferGeometry();
      g.setAttribute('corner', corner);
      for (const [name, size, from] of parts) g.setAttribute(name, new THREE.InterleavedBufferAttribute(some, size, from));
      g.setDrawRange(0, 6);
      g.instanceCount = some.count;
      const mesh = this.mesh(g, look);
      this.steps.push(() => ({ what: mesh }));
    }
  }

  /** auNebula::RenderNebulaVolume (auNebula.cpp:692-727) and NebulaVolume.f.glsl: over the particles, the same nebula as a glow that hides what is behind it. */
  private volume(n: NonNullable<SkyMade['nebula']>, face: THREE.IUniform): void {
    const v = n.volume;
    const cells = this.keep(new THREE.Data3DTexture(v.cells, VOLUME, VOLUME, VOLUME));
    cells.type = THREE.FloatType;
    cells.format = THREE.RGBAFormat;
    cells.internalFormat = 'RGBA16F';
    cells.minFilter = cells.magFilter = THREE.LinearFilter;
    cells.needsUpdate = true;
    const corner = (c: readonly number[]): THREE.Vector3 => new THREE.Vector3(...n.way).add(new THREE.Vector3(...c));
    // The mean of the particles' picture, its colors times its alpha (NebTextureMean, :569-597), and how large a particle is.
    const gain = (4 * (4 / 300) ** 2) / Math.max(1e-9, v.cell);
    const look = material(
      SCREEN,
      `precision highp float;
precision highp sampler3D;
uniform sampler3D cells;
uniform mat3 face;
uniform vec3 boxMin, boxMax, emitGain;
uniform float absorbGain;
in vec2 uv;
out vec4 color;
const int STEPS = 144;
void main() {
  vec3 dir = normalize(transpose(face) * vec3(uv * 2. - 1., -1.));
  vec3 inv = 1. / dir;
  vec3 t0 = boxMin * inv, t1 = boxMax * inv;
  vec3 tmin = min(t0, t1), tmax = max(t0, t1);
  float tn = max(max(tmin.x, tmin.y), max(tmin.z, 0.));
  float tf = min(min(tmax.x, tmax.y), tmax.z);
  if (tf <= tn) { color = vec4(0., 0., 0., 1.); return; }
  float dt = (tf - tn) / float(STEPS);
  float jitter = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
  vec3 size = boxMax - boxMin;
  vec3 light = vec3(0.);
  float trans = 1.;
  for (int i = 0; i < STEPS; i++) {
    vec4 v = texture(cells, ((tn + (float(i) + jitter) * dt) * dir - boxMin) / size);
    light += trans * v.rgb * emitGain * dt;
    trans *= exp(-v.a * absorbGain * dt);
    if (trans < .005) break;
  }
  float n = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
  color = vec4(max(light + vec3((n - .5) / 255.), 0.), trans);
}`,
      { face, cells: { value: cells }, boxMin: { value: corner(v.min) }, boxMax: { value: corner(v.max) }, emitGain: { value: new THREE.Vector3(...ROCK_MEAN).multiplyScalar(gain) }, absorbGain: { value: v.absorbs * 0.25 } },
      { ...add, blendSrc: THREE.OneFactor, blendDst: THREE.SrcAlphaFactor },
    );
    const mesh = this.mesh(screen(), look);
    for (let strip = 0; strip < STRIPS; strip++) this.steps.push(() => ({ what: mesh, strip }));
  }

  /**
   * AuVolClouds::DrawNebulaFog (src/lib/graphics/auvolclouds.cpp:1718-1776) and NebulaFog.f.glsl. The game works it out again for each picture; but it is some hundred miles deep
   * and the ship stands still in it, so one time does. It goes twice as many steps, evenly, where the game shakes its 32 and blurs them.
   */
  private gasOf(g: NonNullable<SkyMade['gas']>, face: THREE.IUniform): THREE.Object3D {
    const pattern = this.keep(new THREE.Data3DTexture(g.pattern, NOISE, NOISE, NOISE));
    pattern.format = THREE.RGBAFormat;
    pattern.minFilter = THREE.LinearMipmapLinearFilter;
    pattern.magFilter = THREE.LinearFilter;
    pattern.generateMipmaps = true;
    pattern.wrapS = pattern.wrapT = pattern.wrapR = THREE.RepeatWrapping;
    pattern.needsUpdate = true;
    const look = material(
      SCREEN,
      `precision highp float;
precision highp sampler3D;
uniform sampler3D pattern;
uniform mat3 face;
uniform vec3 gas, offset;
uniform float density;
in vec2 uv;
out vec4 color;
const int STEPS = 64;
/** Lengths are in shares of how far the gas is seen. A cell of the pattern is .26 of it. */
float thick(vec3 p, out float tint) {
  vec3 q = p / .26 + offset;
  vec4 a = textureLod(pattern, q, 0.);
  vec4 b = textureLod(pattern, q * 2.73 + vec3(.37, .11, .73), 0.);
  tint = a.b;
  float shape = a.r * .62 + b.g * .38;
  return clamp((shape - .42) * 2.6, 0., 1.) * mix(.35, 1., smoothstep(.25, .75, a.a));
}
void main() {
  vec3 d = normalize(transpose(face) * vec3(uv * 2. - 1., -1.));
  float left = 1.;
  vec3 sum = vec3(0.);
  for (int i = 0; i < STEPS; i++) {
    float t = (float(i) + .5) / float(STEPS);
    float tint;
    float g = thick(d * t, tint);
    float edge = smoothstep(0., .004, t) * (1. - smoothstep(.55, 1., t));
    float alpha = 1. - exp(-g * density * 3.2 * edge / float(STEPS));
    sum += gas * mix(.55, 1.45, tint) * (.75 + .5 * g) * alpha * left;
    left *= 1. - alpha;
  }
  color = vec4(sum, 1. - left);
}`,
      { face, pattern: { value: pattern }, gas: { value: new THREE.Vector3(...g.color) }, density: { value: g.density }, offset: { value: new THREE.Vector3(...g.offset) } },
      { blending: THREE.NoBlending },
    );
    return this.mesh(screen(), look);
  }

  /** What only the drawing needed. */
  private free(): void {
    for (const d of this.drop.splice(0)) d.dispose();
    this.steps.length = 0;
    this.scene.clear();
  }

  dispose(): void {
    this.free();
    this.done = true;
    this.cube.dispose();
    this.gas?.dispose();
  }
}

const ROCK_MEAN = [0.109832, 0.099616, 0.093774] as const;

/** One triangle over the whole face. */
const SCREEN = `in vec2 position;
out vec2 uv;
void main() {
  uv = position * .5 + .5;
  gl_Position = vec4(position, 0., 1.);
}`;
function screen(): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(new Float32Array([-1, -1, 3, -1, -1, 3]), 2));
  return g;
}
