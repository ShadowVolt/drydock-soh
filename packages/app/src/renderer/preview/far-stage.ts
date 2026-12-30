// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// The far things of Preview's picture, and where they are drawn (core-rs/rust/src/preview/PLANET.md, The far scene). The sky, the globes, their clouds, another ship and what flies between hang themselves into one group, `FarThings.group`, and know nothing
// more. That group lies in one of two places:
// - among what is round the ship, before it in the one drawing to the canvas, as it was before there were passes. So it is at `simple`, and wherever a stage can't be had;
// - in the stage's scene: drawn before the ship into a picture with a depth that can be read, on which the air and the clouds are laid, and which then is the first thing the canvas shows.
// Their materials are the same in both: the far projection without an end, z = w - 2 near (flying-look.ts).
import * as THREE from 'three';
import type { PreviewWorld } from '@drydock-soh/core-rs';
import type { AirUniforms } from './air-look';
import { CardTime } from './card-time';
import { kindOf, type Drawn, type PlanetLevel } from './planet-level';

/** What a picture's passes go by: the eye by the nearest globe, **in that globe's own frame** (poles on z, longitude 0 on x), in feet from its middle. */
export interface FarView {
  /** The ship's time, ms: clouds drift and waves go by it. */
  readonly moment: number;
  /** Its place in `PreviewWorld.globes`. */
  readonly of: number;
  readonly globe: PreviewWorld['globes'][number];
  readonly eye: THREE.Vector3;
  /** The place whose light and air the picture has: the eye's own, but in the view from above the ship's (LightEyeHere, there the person's: OpenShoresMain@063e763 src/lib/graphics/auvolclouds.cpp:1693). */
  readonly light: THREE.Vector3;
  /** The camera's ways, of length 1. */
  readonly forward: THREE.Vector3;
  readonly right: THREE.Vector3;
  readonly up: THREE.Vector3;
  /** Half the angle of view as a tangent, across and up: `FarThings.before` writes the camera's own. */
  readonly tanHalf: THREE.Vector2;
  /** The far things' near plane, feet (FlyingWorld.farNear). */
  readonly near: number;
  /** The way to its sun, and the sun's color, 0 to 1. */
  readonly sunWay: THREE.Vector3;
  readonly sunColor: THREE.Vector3;
  /** The eye is under the sea: no pass wants anything then. */
  readonly wet: boolean;
  /** The view from above. Its ship is at `light`, and reaches so many feet from there. */
  readonly above: boolean;
  readonly shipReach: number;
}

/** Those numbers as every pass's shader reads them, with the depth of the far things. One set for all, written once a picture by the stage. */
export interface FarUniforms {
  readonly eyePos: THREE.IUniform<THREE.Vector3>;
  readonly camF: THREE.IUniform<THREE.Vector3>;
  readonly camR: THREE.IUniform<THREE.Vector3>;
  readonly camU: THREE.IUniform<THREE.Vector3>;
  readonly tanHalf: THREE.IUniform<THREE.Vector2>;
  readonly farNear: THREE.IUniform<number>;
  readonly texDepth: THREE.IUniform<THREE.Texture | null>;
}
export const farUniforms = (): FarUniforms => ({
  eyePos: { value: new THREE.Vector3() },
  camF: { value: new THREE.Vector3(0, 1, 0) },
  camR: { value: new THREE.Vector3(1, 0, 0) },
  camU: { value: new THREE.Vector3(0, 0, 1) },
  tanHalf: { value: new THREE.Vector2(1, 1) },
  farNear: { value: 1 },
  texDepth: { value: null },
});

/**
 * For the passes' shaders, with the game's names, and in place of its `depthP`, which is of another projection: ours is z = w - 2 near, so the depth read is 1 - near / distance ahead. `vertUV` comes from `PASS_VERTEX`.
 */
export const FAR_GLSL = `
uniform vec3 eyePos;
uniform vec3 camF;
uniform vec3 camR;
uniform vec3 camU;
uniform vec2 tanHalf;
uniform float farNear;
uniform sampler2D texDepth;
/** The way through a place of the picture, of length 1. */
vec3 farWay( vec2 uv ) {
	return normalize( camF + camR * ( uv.x * 2.0 - 1.0 ) * tanHalf.x + camU * ( uv.y * 2.0 - 1.0 ) * tanHalf.y );
}
/** How far along \`way\` what stands there is, in feet; 1e30 for the open sky, where z is 1. */
float farOff( float z, vec3 way ) {
	return z >= 1.0 ? 1e30 : farNear / ( 1.0 - z ) / max( dot( way, camF ), 1e-4 );
}
`;
/** One triangle over all of it (VolCloudQuad.v.glsl); its geometry is three corners at -1 and 3. Passes are GLSL3 (`THREE.GLSL3`), for texelFetch and two outputs. */
export const PASS_VERTEX = `
out vec2 vertUV;
void main() {
	vertUV = position.xy * 0.5 + 0.5;
	gl_Position = vec4( position.xy, 0.0, 1.0 );
}
`;

/** The order of the passes, the game's (DaWorldGlobe's drawing from within, PLANET.md): all after the far things themselves. The old clouds come last, as each has its own haze to where it is (clouds.ts). */
export const PASS = Object.freeze({ shadow: 10, scatter: 20, clouds: 30, haze: 40, flat: 50 });

/** One step on the finished far things: the shadow and the clouds are P5's (clouds.ts), the second air and the haze P4's (air-look.ts). */
export interface FarPass {
  readonly order: number;
  /** `blends`: drawn over the picture there is. `replaces`: reads that picture (`from`) and gives a whole new one. */
  readonly how: 'blends' | 'replaces';
  /** Whether it has anything to do in this picture, or is left out. Asked once a picture, before the first pass. */
  wants(v: FarView, level: PlanetLevel): boolean;
  /** `far` and `air` are the same objects in every picture, so a material keeps their uniforms from when it is made. It leaves the renderer's target as it likes, and blending and the like to its materials. `to` has no depth of its own; `from` is null for one that blends. */
  draw(renderer: THREE.WebGLRenderer, v: FarView, io: { readonly from: THREE.Texture | null; readonly to: THREE.WebGLRenderTarget; readonly far: FarUniforms; readonly air: AirUniforms }): void;
  /** What it keeps by the picture's size, or from the picture before (the clouds' history), is let go. */
  forget(): void;
  /** It must not throw. */
  dispose(): void;
}

/** The material of a pass: GLSL3 with `PASS_VERTEX`, on no depth, and written as it is unless `o` has a blending. */
export const passMaterial = (o: THREE.ShaderMaterialParameters): THREE.ShaderMaterial =>
  new THREE.ShaderMaterial({ glslVersion: THREE.GLSL3, vertexShader: PASS_VERTEX, depthTest: false, depthWrite: false, toneMapped: false, blending: THREE.NoBlending, ...o });

/** The one triangle a pass is drawn with, and what three wants round it. */
export class Whole {
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.Camera();
  readonly mesh = new THREE.Mesh<THREE.BufferGeometry, THREE.Material>(new THREE.BufferGeometry(), undefined);

  constructor() {
    this.mesh.geometry.setAttribute('position', new THREE.BufferAttribute(Float32Array.of(-1, -1, 0, 3, -1, 0, -1, 3, 0), 3));
    this.mesh.frustumCulled = false;
    this.mesh.raycast = () => undefined;
    this.scene.add(this.mesh);
  }

  /** `material` over all of `to`, whose old picture stays where it blends: the stage has the renderer's own clearing off while passes are drawn. */
  draw(renderer: THREE.WebGLRenderer, material: THREE.Material, to: THREE.WebGLRenderTarget): void {
    this.mesh.material = material;
    renderer.setRenderTarget(to);
    renderer.render(this.scene, this.camera);
  }

  /** The materials are their owner's. */
  dispose(): void {
    this.mesh.geometry.dispose();
  }
}

/** The scene, the targets and the passes. Nothing outside of this file makes or resizes a whole-size target; a pass owns its smaller ones. */
export interface FarStage {
  readonly scene: THREE.Scene;
  /** The finished picture as the canvas's first object: at `renderOrder` -200, without depth, one texel a pixel. */
  readonly shown: THREE.Mesh;
  /**
   * All of it, before the canvas is drawn: the scene into the target (RGBA8, 4 samples, with a depth picture of 24 bits), then the passes by their order. The size follows the canvas. All it changes of the renderer is put back.
   * It throws where a target can't be had or a shader doesn't build: then the far things go with the ship again.
   * **Stored colors all the way:** `nothing` is written as it is, and three must encode nothing (PLANET.md, Traps).
   */
  draw(
    renderer: THREE.WebGLRenderer,
    camera: THREE.Camera,
    v: FarView,
    air: AirUniforms,
    nothing: THREE.Vector3,
    passes: readonly FarPass[],
    occlude?: (renderer: THREE.WebGLRenderer, camera: THREE.Camera) => void,
  ): void;
  dispose(): void;
}

/** Samples of a pixel's edges, as the canvas has with its own smoothing. */
const SAMPLES = 4;
const SHOWN = -200;
const COPY = `
uniform sampler2D texScene;
out vec4 fragColor;
void main() {
	fragColor = vec4( texelFetch( texScene, ivec2( gl_FragCoord.xy ), 0 ).rgb, 1.0 );
}
`;

/** One picture as another. */
export const copyMaterial = (): THREE.ShaderMaterial => passMaterial({ uniforms: { texScene: { value: null } }, fragmentShader: COPY });

/** A picture of stored colors that a pass writes, or reads texel by texel. */
const pictureTarget = (wide: number, high: number, o: THREE.RenderTargetOptions): THREE.WebGLRenderTarget =>
  new THREE.WebGLRenderTarget(wide, high, { minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter, generateMipmaps: false, colorSpace: THREE.NoColorSpace, ...o });

class Stage implements FarStage {
  readonly scene = new THREE.Scene();
  readonly shown: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
  private readonly whole = new Whole();
  private readonly copy = copyMaterial();
  private readonly show = copyMaterial();
  private readonly size = new THREE.Vector2();
  /** What the far things are drawn into; it has samples, so no pass can draw into it. */
  private first: THREE.WebGLRenderTarget | null = null;
  /** What the passes draw into, each made when one first needs it: one is enough where nothing but the second air replaces. */
  private readonly spare: (THREE.WebGLRenderTarget | null)[] = [null, null];

  /** `resized`: the targets are made anew. */
  constructor(private readonly far: FarUniforms, private readonly resized: () => void) {
    this.shown = new THREE.Mesh(this.whole.mesh.geometry, this.show);
    this.shown.renderOrder = SHOWN;
    this.shown.frustumCulled = false;
    this.shown.raycast = () => undefined;
  }

  draw(
    renderer: THREE.WebGLRenderer,
    camera: THREE.Camera,
    v: FarView,
    air: AirUniforms,
    nothing: THREE.Vector3,
    passes: readonly FarPass[],
    occlude?: (renderer: THREE.WebGLRenderer, camera: THREE.Camera) => void,
  ): void {
    const gl = renderer.getContext();
    if (gl.isContextLost()) return; // it comes back, and three with it
    const was = { target: renderer.getRenderTarget(), color: renderer.getClearColor(new THREE.Color()), alpha: renderer.getClearAlpha(), autoClear: renderer.autoClear, onShaderError: renderer.debug.onShaderError };
    // three only logs a program that doesn't link, and draws nothing with it.
    let broken: string | null = null;
    renderer.debug.onShaderError = (g, program, vertex, fragment) => {
      broken ??= [g.getProgramInfoLog(program), g.getShaderInfoLog(vertex), g.getShaderInfoLog(fragment)].filter(Boolean).join('\n') || 'no reason given';
    };
    renderer.autoClear = false;
    try {
      const first = this.fit(renderer);
      this.write(v, first);
      renderer.setRenderTarget(first);
      // Taken as linear, which three writes as it is into a target. Only after the target is set: it goes by that.
      renderer.setClearColor(new THREE.Color().setRGB(nothing.x, nothing.y, nothing.z, THREE.LinearSRGBColorSpace), 1);
      renderer.clear();
      occlude?.(renderer, camera);
      renderer.render(this.scene, camera);

      let now = first;
      for (const p of passes) {
        if (p.how === 'replaces') {
          const to = this.other(now);
          p.draw(renderer, v, { from: now.texture, to, far: this.far, air });
          now = to;
          continue;
        }
        if (now === first) {
          now = this.other(first);
          this.copy.uniforms.texScene!.value = first.texture;
          this.whole.draw(renderer, this.copy, now);
        }
        p.draw(renderer, v, { from: null, to: now, far: this.far, air });
      }
      this.show.uniforms.texScene!.value = now.texture;
      if (broken !== null) throw new Error(`A shader of the far things did not build: ${broken}`);
    } finally {
      renderer.debug.onShaderError = was.onShaderError;
      renderer.autoClear = was.autoClear;
      renderer.setRenderTarget(was.target);
      renderer.setClearColor(was.color, was.alpha);
    }
  }

  /** The first target at the canvas's size. */
  private fit(renderer: THREE.WebGLRenderer): THREE.WebGLRenderTarget {
    const { x, y } = renderer.getDrawingBufferSize(this.size);
    if (this.first?.width === x && this.first.height === y) return this.first;
    const most = renderer.capabilities.maxTextureSize;
    if (x > most || y > most) throw new Error(`The picture is ${x} by ${y}, and the card takes ${most}`);
    this.letGo();
    this.resized();
    const depth = new THREE.DepthTexture(x, y, THREE.UnsignedIntType); // 24 bits
    depth.minFilter = depth.magFilter = THREE.NearestFilter;
    // Its depth is read after the samples are gone: three takes it along where there is a depth picture (tried with 0.187: exact, and an edge has one of its samples' depth).
    const first = (this.first = pictureTarget(x, y, { samples: SAMPLES, depthBuffer: true, depthTexture: depth, resolveDepthBuffer: true }));
    renderer.setRenderTarget(first);
    const gl = renderer.getContext();
    const state = gl.checkFramebufferStatus(gl.FRAMEBUFFER);
    if (state !== gl.FRAMEBUFFER_COMPLETE) throw new Error(`The card has no target of ${x} by ${y} with a depth picture (${state})`);
    return first;
  }

  private other(than: THREE.WebGLRenderTarget): THREE.WebGLRenderTarget {
    const i = this.spare[0] === than ? 1 : 0;
    return (this.spare[i] ??= pictureTarget(this.first!.width, this.first!.height, { depthBuffer: false }));
  }

  private write(v: FarView, first: THREE.WebGLRenderTarget): void {
    const f = this.far;
    f.eyePos.value.copy(v.eye);
    f.camF.value.copy(v.forward);
    f.camR.value.copy(v.right);
    f.camU.value.copy(v.up);
    f.tanHalf.value.copy(v.tanHalf);
    f.farNear.value = v.near;
    f.texDepth.value = first.depthTexture;
  }

  private letGo(): void {
    this.first?.dispose();
    this.first = null;
    this.spare.forEach((t, i) => {
      t?.dispose();
      this.spare[i] = null;
    });
  }

  dispose(): void {
    this.letGo();
    this.whole.dispose();
    this.copy.dispose();
    this.show.dispose();
  }
}

/** `far`: written once a picture. `resized`: called when the picture has another size, for every pass to `forget`, drawn or not. The targets come with the first picture, and `draw` is what throws where the card can't. */
export const openStage = (far: FarUniforms, resized: () => void): FarStage => new Stage(far, resized);

export class FarThings {
  /** All that is far, in the ship's frame. Its order is flying.ts's. */
  readonly group = new THREE.Group();
  /** By `order`, whoever adds them; both writers' add theirs when they are there. */
  readonly passes: FarPass[] = [];
  /** What shows where nothing is drawn, in stored values. */
  readonly nothing = new THREE.Vector3();
  /** For the next picture; null where there is no globe to go by. */
  view: FarView | null = null;
  /** Its air, written with it (air-look.ts fillAir): one object for as long as this lives. */
  air: AirUniforms | null = null;
  private drawn: Drawn = { planets: 'simple', clouds: 'old' };
  /** They outlive a stage, as the passes' shaders do. */
  private readonly uniforms = farUniforms();
  private stage: FarStage | null = null;
  /** It couldn't be had once, and isn't tried again. */
  private failed = false;

  /** Whether the shaders of another kind are built. Asked once a picture while one is wanted; until then the pictures stay as they are, as the page would stand still. */
  ready: ((next: Drawn) => boolean) | null = null;
  /** Optional callback to stamp depth = 0.0 for opaque ship surfaces before rendering far planet geometry. */
  occlude: ((renderer: THREE.WebGLRenderer, camera: THREE.Camera) => void) | null = null;
  /** The card's time for the stage's part of a picture; for whoever goes by it. */
  readonly card = new CardTime();

  /** `round`: what is drawn round the ship to the canvas. */
  constructor(private readonly round: THREE.Group) {
    this.group.name = 'far things';
    round.add(this.group);
  }

  /** One of the shaders can't be had: no stage from here on. */
  refuse(why: string): void {
    console.error('A shader of the far things did not build; they go with the ship', why);
    this.failed = true;
  }

  /** Whether they are drawn into the stage's target next, as far as is known. */
  get staged(): boolean {
    return this.drawn.planets !== 'simple' && this.view !== null;
  }

  /** Before each picture. The answer is what it gets: `simple` where a stage was wanted and can't be had, and as before while the shaders of another kind are being built. At a level but `simple`, with a `view`, the picture has a stage: the haze of the globe it goes by is a pass then and not the materials'. */
  at(wanted: Drawn): Drawn {
    const next: Drawn = this.failed ? { planets: 'simple', clouds: 'old' } : wanted;
    if (!this.failed && kindOf(next) !== kindOf(this.drawn) && this.ready?.(next) === false) return this.drawn;
    this.drawn = next;
    if (next.planets === 'simple' && this.stage) this.close();
    return next;
  }

  /** Called by the viewport right before it draws the ship. */
  before(renderer: THREE.WebGLRenderer, camera: THREE.Camera): void {
    const { view, air } = this;
    const level = this.drawn.planets;
    if (level === 'simple' || !view || !air) return this.close();
    // As the camera has it, to the last bit: the depth is taken apart by it.
    view.tanHalf.set(1 / camera.projectionMatrix.elements[0]!, 1 / camera.projectionMatrix.elements[5]!);
    try {
      if (!this.stage) {
        this.stage = openStage(this.uniforms, () => this.passes.forEach((p) => p.forget()));
        this.stage.scene.add(this.group);
        this.round.add(this.stage.shown);
      }
      this.card.begin(renderer);
      this.stage.draw(
        renderer,
        camera,
        view,
        air,
        this.nothing,
        this.passes.filter((p) => p.wants(view, level)).sort((a, b) => a.order - b.order),
        this.occlude ?? undefined,
      );
    } catch (e) {
      console.error('The far things could not be drawn by themselves; they go with the ship from here on', e);
      this.failed = true;
      this.close();
    } finally {
      this.card.end();
    }
  }

  /** The far things go back among what is round the ship. */
  private close(): void {
    if (!this.stage) return;
    this.round.add(this.group);
    this.stage.shown.removeFromParent();
    this.stage.dispose();
    this.stage = null;
    for (const p of this.passes) p.forget();
  }

  /** It must not throw. Whoever put things in the group or the list has taken them out. */
  dispose(): void {
    this.card.dispose();
    this.close();
    this.group.removeFromParent();
  }
}
