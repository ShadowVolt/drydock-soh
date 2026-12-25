// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The world in the picture while the ship flies (core-rs/rust/src/preview/FLIGHT.md, job F3): the globes with their ground, sea and haze, the stars, the trail, the specks and the warp tunnel. The core says how the
// ship lies and what is in the world, and picks the tiles of ground to draw; this keeps and draws them.
//
// **The scene stays in the ship's frame.** The world is a group in it whose matrix is the inverse of the ship's, at the moment of the picture. Places in the world are doubles of up to 1e9 ft: three.js keeps its matrices in doubles too and makes
// floats of them only when they go to the card, after the eye's was multiplied in. So a thing of the world is right to the hundredth of a foot as long as its own points are counted from a middle near it, and no large place is ever in a
// vertex buffer (flying-look.ts has how the shaders keep to it).
//
// **Far and near in one drawing.** 1.5 ft and a moon 30 km off don't go into one depth; the game draws in two passes. Here all of it is in three's one list, by `renderOrder`: sky and stars, then the globes from the farthest to the
// nearest, each its air, its ground and its sea, then the specks and the tunnel, all by a projection of their own; then the depth is cleared; then the ship. For an eye outside the ship the tiles near it are drawn once more, among the
// ship, so that a hill or the sea can stand before it. For one in a room they aren't: whatever of the ship is seen stands before the ground, and no sea comes up through the floor of a ship that floats.
// The far things hang in a group of their own (far-stage.ts), which can also be drawn by itself first, for air and clouds: core-rs/rust/src/preview/PLANET.md.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { PreviewFrame, PreviewGround, PreviewWorld } from '@drydock-soh/core-rs';
import type { LibraryTextureAnswer } from '../../shared/library-texture';
import type { PreviewAsk } from '../../shared/preview-protocol';
import { questions } from '../../shared/questions';
import { GamePictures, pixelTexture, type FetchPicture } from '../view/game-pictures';
import { ShipGlow } from '../view/ship-glow';
import type { Box } from '../view/ship-scene';
import { matrixOf, PutElsewhere, type Goes, type Lies } from './between';
import { airMaterial, depthMaterial, globeUniforms, GROUND_LAYERS, groundMaterial, SEA_FLOW_FT_S, SEA_TINT, seaMaterial, type GlobeUniforms } from './flying-look';
import { SPECK_NEAR_FT, SPECK_SIZE, Specks, Trail } from './flying-path';
import { bringClouds, type Clouds } from './clouds';
import { AIR_SEEN_RADII, AIR_TOP_FT, airUniforms, fillAir, hazeDensity, hazePass, scatterPass } from './air-look';
import type { FarPass, FarThings, FarView } from './far-stage';
import { groundOf, type GroundOf } from './ground-look';
import { LevelKeeper, SCREEN, type CloudChoice, type Drawn, type PlanetChoice } from './planet-level';
import { starlight, type SeenStar, type Sky } from './sky';
import { ownTurn } from './own-turn';

const FEET_PER_METER = 3.280839895013123;
/** A habitable world's sea, seen from in it, and its fog, a foot (daworld.cpp:588-592, SeaFogDensity). */
const SEA = new THREE.Vector3(0.1, 0.31, 0.435);
const SEA_FOG = 0.0125;
/** No light of the sun gets deeper: 1000 m (OpenShoresMain@063e763 src/lib/util/audef.h:1470-1473). */
const SEA_DARK_FT = 1_000 * FEET_PER_METER;
/** The hole in the sea in the view from above, 250 m round the eye (daworldglobe.cpp:4113). It opens as the one looked down on goes under, whole from so deep on. */
const HOLE_FT = 250 * FEET_PER_METER;
const HOLE_DEEP_FT = 6;
/** The light of the stars until the sky is made (rust: lighting.rs PREVIEW_AMBIENT). */
const STARLIGHT = 0.2;
/** The standard world's radius, and its pull there. */
const STANDARD_FT = 6_400 * FEET_PER_METER;
const PULL = 32;
/** 2 FeetPerOrbit (daunit.cpp:1510). */
export const TUNNEL_FT = 2 * 214_800 * FEET_PER_METER;
/** Half of the eye's angle of view from top to bottom, as a tangent (viewport.ts eyeFovDeg, at the most). */
const HALF_VIEW = Math.tan(Math.PI / 6);

/** Numbers of an index list. */
const CUT_LONG = 6_144;
/** New tiles in one answer: at first, and while one flies. */
const FIRST_TILES = 64;
const MORE_TILES = 8;
/** Tiles kept at the most, drawn or not. */
const KEPT_TILES = 400;
/** The eye asks anew once it has gone so far: feet, or a share of its height. */
const ASK_FT = 8;
const ASK_SHARE = 0.02;
/** A globe that looks smaller than this, by its radius over its distance, isn't drawn: under a pixel. */
const LEAST_SEEN = 3e-4;

/** The order of the picture (the head of this file); the sky's own are from -101 to -80. */
const GLOBES = -70;
/** Its air, its ground, its sea, and its clouds. */
const EACH_GLOBE = 4;
const CLOUDS_AT = 3;
const SPECKS = -30;
const TUNNEL = -29;
const CLEARED = -20;
const NEAR_GROUND = 1;
/** Ground that writes its depth alone: before the ship, so that none of what it hides is drawn. */
const NEAR_DEPTH = -19;
const NEAR_SEA = -2;

export type AskGround = (of: PreviewWorld, ask: Omit<Extract<PreviewAsk, { type: 'ground' }>, 'type'>) => void;

export interface FlyingDeps {
  readonly sky: Sky;
  /** Where all that is far is hung, and drawn. */
  readonly far: FarThings;
  /** How much of the planets the user wants, and which clouds (Settings.previewPlanets, previewClouds): asked at each picture, as they change in flight. */
  planets(): PlanetChoice;
  clouds(): CloudChoice;
  /** The design that runs, for its engines. */
  readonly design: api.Design;
  /** The ship's box in its own frame. */
  readonly box: Box | null;
  readonly askGround: AskGround;
  /** DocumentHost.libraryTexture. */
  library(id: number, maxSize: number): Promise<LibraryTextureAnswer>;
  /** A picture of the game's by its file. */
  readonly picture: FetchPicture;
}

/** What of a picture the world goes by. */
export interface Shown {
  /** The picture's own time (requestAnimationFrame's), ms. */
  readonly at: number;
  /** The ship's time, in ms. */
  readonly moment: number;
  readonly lies: Lies;
  readonly goes: Goes;
  /** In the ship's frame. */
  readonly eye: THREE.Matrix4;
  /** Width by height of the view. */
  readonly aspect: number;
  /** It is the view from above; and where the one it looks down on is, in the ship's frame. */
  readonly above: boolean;
  readonly body: THREE.Vector3 | null;
  /** How near before the eye something else is drawn with the far things, in feet (fight-view.ts); left out for nothing. The near plane then lies no farther than this. */
  readonly nearest?: number;
}

interface Tile {
  readonly key: number;
  readonly at: THREE.Vector3;
  readonly reach: number;
  readonly ground: Float32Array;
  readonly sea: Float32Array | null;
  /** Its own faces, where a crater's rim or a shore crosses it. */
  readonly own: OwnFaces | null;
  /** By [far, near]. */
  readonly grounds: readonly THREE.Mesh[];
  readonly seas: readonly THREE.Mesh[];
  /** When it was drawn last. */
  used: number;
}

/** The faces of one tile, in parts that a cut is put together of (PreviewGround.parts). There is one list for the card, as long as all of them, which is written anew for another cut. */
interface OwnFaces {
  readonly parts: readonly { readonly sides: number; readonly cut: number; readonly faces: Uint16Array }[];
  readonly index: THREE.BufferAttribute;
  /** The cut that is in it. */
  cut: number;
}

/** The eye over what is under it. */
interface Under {
  /** Feet from the eye down to the ground, and to the sea where there is one. */
  readonly ground: number;
  readonly sea: number | null;
}

/** One globe's shaders and what they read. */
class GlobeLook {
  readonly u: GlobeUniforms = globeUniforms();
  readonly shell = { value: 0 };
  readonly full = { value: 0 };
  readonly under = { value: 0 };
  readonly wind = { value: new THREE.Vector3(1, 0, 0) };
  readonly fromWaves = { value: new THREE.Vector3() };
  readonly middle: THREE.Vector3;
  readonly sunWay: THREE.Vector3;
  readonly sunColor: THREE.Vector3;
  /** The air's color, 0 to 1 (DaWorld::AtmosphereColorStatic, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:1007-1026). */
  readonly air: THREE.Vector3;
  /** From the world's frame to its own. */
  readonly own: THREE.Matrix3;
  /** By [far, near]. */
  readonly grounds: readonly THREE.ShaderMaterial[];
  readonly seas: readonly THREE.ShaderMaterial[];
  readonly airMesh: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> | null;
  /** Of the ground as it was before the game's; null in a world that is `planet`, whose `ground` has its own. */
  readonly pictures: THREE.DataArrayTexture | null;
  readonly ground: GroundOf | null;
  /** Its place in the order of the picture. */
  order = 0;
  /** Where the waves are counted from, in the world. */
  private readonly waves = new THREE.Vector3(Infinity, 0, 0);

  constructor(
    readonly globe: PreviewWorld['globes'][number],
    world: PreviewWorld,
    ball: THREE.BufferGeometry,
    shared: { readonly farNear: THREE.IUniform<number>; readonly water: THREE.IUniform; readonly ripples: THREE.IUniform; readonly time: THREE.IUniform; readonly flow: THREE.IUniform },
    d: FlyingDeps,
    private readonly over: () => boolean,
  ) {
    const star = world.stars[globe.star]!;
    this.middle = new THREE.Vector3().fromArray(globe.middle);
    this.sunWay = new THREE.Vector3().fromArray(star.middle).sub(this.middle).normalize();
    this.sunColor = new THREE.Vector3().fromArray(star.color).divideScalar(255);
    this.air = new THREE.Vector3().fromArray(globe.airColor).divideScalar(255);
    this.own = ownTurn(globe.own);
    this.u.radius.value = globe.radius;
    this.u.top.value = (globe.radius + AIR_TOP_FT) / globe.radius;
    this.u.air.value.copy(this.air);
    this.u.sunWay.value.copy(this.sunWay);
    this.u.sunColor.value.copy(this.sunColor);
    this.ground = world.planet ? groundOf(globe, this.u, shared.farNear, { library: (id, most) => d.library(id, most), picture: d.picture, over }) : null;
    this.pictures = this.ground ? null : this.layers(d.library);
    const near = { value: 0 };
    const ofGround = { pictures: { value: this.pictures }, grass: { value: globe.sea && globe.air > 0 ? 1 : 0 } };
    this.grounds = this.ground?.materials ?? [groundMaterial(this.u, ofGround, shared.farNear), groundMaterial(this.u, ofGround, near)];
    for (const m of this.grounds) m.side = THREE.DoubleSide;
    const { water, ripples, time, flow } = shared;
    const ofSea = { water, ripples, time, flow, wind: this.wind, fromWaves: this.fromWaves, under: this.under, seaTint: { value: new THREE.Vector4(...(globe.look?.sea?.tint ?? SEA_TINT)) }, waterMean: { value: new THREE.Vector3().fromArray(api.LIBRARY_COLOURS[api.TEXTURE_LIBRARY.find((x) => x.file === 'SeaWater.png')?.id ?? -1] ?? [60, 98, 129]).divideScalar(255) }, gravity: { value: PULL * (globe.radius / STANDARD_FT) } };
    this.seas = globe.sea ? [seaMaterial(this.u, ofSea, shared.farNear, false), seaMaterial(this.u, ofSea, near, true)] : [];
    this.airMesh = globe.air > 0 ? new THREE.Mesh(ball, airMaterial(this.u, { shell: this.shell, full: this.full })) : null;
    if (this.airMesh) {
      // A little wide, as its faces cut the corners off the ball; the shader has the true edge.
      this.airMesh.scale.setScalar((globe.radius + AIR_TOP_FT) * 1.01);
      this.airMesh.position.copy(this.middle);
      this.airMesh.frustumCulled = false;
    }
  }

  /** The five pictures of its ground and the grass, in one texture; each its mean color until it comes. */
  private layers(library: FlyingDeps['library']): THREE.DataArrayTexture {
    const files = [...this.globe.pictures.slice(0, GROUND_LAYERS - 1), 'Grass.png'];
    const side = 256;
    const long = side * side * 4;
    const px = new Uint8Array(long * files.length);
    const t = new THREE.DataArrayTexture(px, side, side, files.length);
    t.format = THREE.RGBAFormat;
    t.type = THREE.UnsignedByteType;
    t.colorSpace = THREE.NoColorSpace;
    t.wrapS = t.wrapT = THREE.RepeatWrapping;
    t.minFilter = THREE.LinearMipmapLinearFilter;
    t.magFilter = THREE.LinearFilter;
    t.generateMipmaps = true;
    t.anisotropy = 8;
    t.needsUpdate = true;
    files.forEach((file, layer) => {
      const id = api.TEXTURE_LIBRARY.find((x) => x.file === file)?.id;
      if (id === undefined) return console.error('the texture library has no such ground', file);
      const mean = api.LIBRARY_COLOURS[id] ?? [128, 128, 128];
      for (let i = 0; i < long; i += 4) px.set([mean[0], mean[1], mean[2], 255], layer * long + i);
      library(id, side).then(
        (a) => {
          if (this.over() || !a.ok || a.w !== side || a.h !== side) return;
          // The bottom row first, as the game loads it.
          for (let y = 0; y < side; y++) px.set(a.px.subarray(y * side * 4, (y + 1) * side * 4), layer * long + (side - 1 - y) * side * 4);
          t.needsUpdate = true;
        },
        (e: unknown) => console.error('a picture of the ground could not be had', file, e), // its mean color stays
      );
    });
    return t;
  }

  /** What its shaders go by in the next picture. `eye` in the world's frame; `below` null where no ground is known below it; `under`: how deep under the sea's level the one is whom the view from above looks down on, feet. */
  place(eye: THREE.Vector3, toWorld: THREE.Matrix3, above: boolean, under: number, below: Under | null): { readonly inShell: boolean; readonly wet: boolean; readonly fill: number; readonly airHere: number } {
    const { u, globe } = this;
    const from = eye.clone().sub(this.middle);
    const away = from.length();
    const up = away > 0 ? from.clone().divideScalar(away) : new THREE.Vector3(0, 0, 1);
    const height = away - globe.radius;
    const inShell = height < AIR_TOP_FT;
    const wet = below?.sea != null && below.sea < 0;
    const high = Math.min(1, Math.max(0, height / AIR_TOP_FT));
    // DaWorldGlobe::RenderEnvironmentObject (daworldglobe.cpp:2700-2715): the air's own light and fog go from .45 of the way up to its top.
    const ease = smooth((high - 0.45) / 0.55);
    const airHere = inShell ? globe.air * (1 - height / AIR_TOP_FT) : 0;
    // Low over a globe the ship has the starlight of no place, and from 500 m up that of its place comes in its stead (rust: light.rs, Outside::day_share): the ground the same, or it would differ from the hull that stands on it.
    const placed = starlight() ?? STARLIGHT;
    const stars = placed + (STARLIGHT - placed) * (inShell ? Math.min(1, (1 - height / AIR_TOP_FT) * 1.5) : 0);
    // ComputeSunLight: the sun by its height, and what the water lets through (rust: light.rs sunlight).
    const deep = wet ? -below.sea! / SEA_DARK_FT : 0;
    const through = deep >= 1 ? 0 : 1 - Math.log10(deep * 9 + 1);
    const fill = inShell ? Math.max(0, up.dot(this.sunWay)) * through * through : 0;

    u.toWorld.value.copy(toWorld);
    u.eye.value.copy(from).divideScalar(globe.radius);
    u.starlight.value = stars;
    u.spread.value = inShell ? 1 - ease : 0;
    u.density.value = wet ? 0 : hazeDensity(globe.air, height);
    u.fog.value = wet ? SEA_FOG : above ? 0 : (airHere / 1_000) * (1 - ease);
    u.fogColor.value.copy(wet ? SEA : this.air).multiplyScalar(fill + stars).clampScalar(0, 1);
    const open = above && globe.sea ? Math.min(1, under / HOLE_DEEP_FT) : 0;
    u.hole.value = open > 0 ? Math.cos((HOLE_FT * open) / globe.radius) : 2;
    // From space: over the last tenth of the air and as much as a third of it beyond. The veil begins where the air ends and is whole as far again from it (daworldglobe.cpp:2960-2985).
    u.afar.value = globe.look && globe.air > 0 ? smooth((height / AIR_TOP_FT - 0.9) / 0.4) : 0;
    u.veil.value = globe.look ? globe.air * 0.5 * smooth(height / AIR_TOP_FT - 1) : 0;
    this.under.value = wet ? 1 : 0;
    this.shell.value = globe.air * 0.6;
    this.full.value = globe.air > 0 ? Math.min(1, ((fill + stars) * airHere) / globe.air) : 0;

    // The waves are counted from near by, or their numbers would be too large for a float to tell a ripple (DrawSea, auvolclouds.cpp:2678-2690).
    if (globe.sea && !(this.waves.distanceTo(eye) < 6_000)) {
      this.waves.copy(up).multiplyScalar(globe.radius).add(this.middle);
      const east = new THREE.Vector3(-up.y, up.x, 0);
      this.wind.value.copy(east.lengthSq() > 1e-6 ? east.normalize() : new THREE.Vector3(1, 0, 0));
      if (height > 6_000) this.waves.x = Infinity; // from up there no wave shows
    }
    this.fromWaves.value.copy(Number.isFinite(this.waves.x) ? eye.clone().sub(this.waves) : up);
    return { inShell, wet, fill, airHere };
  }

  dispose(): void {
    for (const m of [...this.grounds, ...this.seas]) m.dispose();
    this.airMesh?.material.dispose();
    this.airMesh?.removeFromParent();
    this.pictures?.dispose();
    this.ground?.dispose();
  }
}

export class FlyingWorld {
  /** What is drawn among the ship, in its frame. */
  readonly group = new THREE.Group();
  /** What is far, in the ship's frame too: it hangs in FlyingDeps.far. */
  private readonly far = new THREE.Group();
  /** What stands in the world, in its frame: with the far things, and among the ship. */
  private readonly farWorld = new THREE.Group();
  private readonly inWorld = new THREE.Group();
  /** On the world's axes, about the ship. */
  private readonly onAxes = new THREE.Group();

  private world: PreviewWorld | null = null;
  private looks: GlobeLook[] = [];
  /** Which level a picture gets, and the one the grounds were told last. */
  private readonly keeper = new LevelKeeper(SCREEN);
  private told: Drawn | null = null;
  /** The air of the globe the view goes by, one object for the whole run. */
  private readonly air = airUniforms();
  /** The second air and the haze. */
  private readonly airPasses: readonly FarPass[];
  /** Of a world that is `planet`, once they are worked out. */
  private clouds: Clouds | null = null;
  private readonly tiles = new Map<number, Tile>();
  private show: readonly (readonly [Tile, number])[] = [];
  private cuts: THREE.BufferAttribute[] = [];
  /** The number of the answer that is waited for; a new start waits for none of the old. */
  private asks = 0;
  private asked: number | null = null;
  private askedAt: THREE.Vector3 | null = null;
  private more = false;
  private picture = 0;
  private inRoom = true;
  private readonly elsewhere = new PutElsewhere();
  private over = false;

  /** The near plane of the far things in the picture `draw` was called for last, for whatever else is drawn with them. */
  readonly farNear = { value: 1 };
  /** The fog the eye is in in that picture, a foot, and its color, as DaSc has it of the place. */
  readonly fog = { density: 0, color: new THREE.Vector3() };
  private readonly time = { value: 0 };
  private readonly flow = { value: new THREE.Vector3() };
  private readonly water: THREE.IUniform<THREE.Texture>;
  private readonly ripples: THREE.IUniform<THREE.Texture>;
  private readonly owned: { dispose(): void }[] = [];

  private readonly pictures: GamePictures;
  private readonly glow: ShipGlow;
  private trail: Trail | null = null;
  private readonly specks = new Specks();
  private readonly speckData = new THREE.InterleavedBuffer(this.specks.out, 4).setUsage(THREE.DynamicDrawUsage);
  private readonly speckPoints: THREE.Points<THREE.BufferGeometry, THREE.ShaderMaterial>;
  private readonly tunnel: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
  private readonly clearer = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial());
  private readonly ball = new THREE.SphereGeometry(1, 64, 32);
  private readonly depthOnly = this.own(depthMaterial());

  constructor(private readonly d: FlyingDeps) {
    this.farWorld.matrixAutoUpdate = this.inWorld.matrixAutoUpdate = false;
    this.far.add(this.farWorld, this.onAxes);
    this.group.add(this.inWorld);
    d.far.group.add(this.far);
    this.airPasses = [this.own(scatterPass(() => this.clouds?.blue ?? null, () => this.told?.clouds ?? 'old')), this.own(hazePass(() => this.clouds?.cover ?? null))];
    d.far.passes.push(...this.airPasses);
    d.far.air = this.air;

    this.pictures = new GamePictures(d.picture, () => undefined);
    const flat = (r: number, g: number, b: number): THREE.Texture => this.own(pixelTexture({ w: 1, h: 1, px: Uint8Array.of(r, g, b, 255) }, false));
    this.water = { value: flat(26, 79, 111) };
    this.ripples = { value: flat(128, 128, 255) };

    // The depth of what is far is forgotten here.
    this.clearer.geometry.setAttribute('position', new THREE.BufferAttribute(new Float32Array(3), 3));
    this.clearer.geometry.setDrawRange(0, 0);
    this.clearer.frustumCulled = false;
    this.clearer.renderOrder = CLEARED;
    this.clearer.onBeforeRender = (renderer, _scene, camera) => {
      renderer.clearDepth();
      const high = renderer.domElement.height;
      this.speckPoints.material.uniforms.focal!.value = (camera.projectionMatrix.elements[5]! * high) / 2 / WINDOW_FOCAL;
      this.glow.place(camera, high);
    };
    this.group.add(this.clearer);

    this.speckPoints = this.makeSpecks();
    this.onAxes.add(this.speckPoints);
    this.tunnel = this.makeTunnel();
    this.far.add(this.tunnel);

    this.glow = new ShipGlow((file) => this.pictures.texture(file, false), []);
    this.group.add(this.glow.group);
  }

  /** Once, before the first `follow`. */
  begin(): void {
    // Where the engines are and how the game colors them; what it shows of a ship under way there isn't of this flight.
    const s = questions.gameStreaks({ design: this.d.design, companion: api.EMPTY_COMPANION }, 'flight', [0, 1, 0]);
    if (s?.glow.length) this.trail = new Trail(s.glow.map((g) => ({ at: g.at, size: g.size })), s.color, s);
  }

  /** Each frame: the globes and stars when there is a new start. */
  follow(frame: PreviewFrame): void {
    this.inRoom = frame.room !== null;
    const put = this.elsewhere.take(frame);
    if (frame.world) this.enter(frame.world);
    else if (put) {
      // In the same world: its globes and tiles stay.
      this.trail?.clear();
      this.keeper.skip();
      this.askedAt = null;
    }
  }

  private enter(world: PreviewWorld): void {
    this.leaveWorld();
    this.world = world;
    this.told = null;
    this.keeper.skip();
    const shared = { farNear: this.farNear, water: this.water, ripples: this.ripples, time: this.time, flow: this.flow };
    this.looks = world.globes.map((g) => new GlobeLook(g, world, this.ball, shared, this.d, () => this.over || this.world !== world));
    for (const l of this.looks) if (l.airMesh) this.farWorld.add(l.airMesh);
    this.trail?.clear();
    if (world.planet) void this.takeClouds(world);
    if (world.globes.some((g) => g.sea)) void this.bringWater();
  }

  private async takeClouds(world: PreviewWorld): Promise<void> {
    try {
      const clouds = await bringClouds(world);
      if (this.over || this.world !== world) return clouds.dispose();
      this.clouds = clouds;
      this.farWorld.add(clouds.group);
      this.d.far.passes.push(...clouds.passes);
    } catch (e) {
      console.error('The clouds could not be made', e); // the sky is clear then
    }
  }

  private waterAsked = false;
  private async bringWater(): Promise<void> {
    if (this.waterAsked) return;
    this.waterAsked = true;
    const take = (u: THREE.IUniform<THREE.Texture>, p: { readonly w: number; readonly h: number; readonly px: Uint8Array }): void => {
      if (this.over) return;
      const t = this.own(pixelTexture({ ...p, repeat: true, mipmaps: true }, false));
      t.anisotropy = 8;
      u.value = t;
    };
    try {
      const id = api.TEXTURE_LIBRARY.find((x) => x.file === 'SeaWater.png')!.id;
      const [water, ripples] = await Promise.all([this.d.library(id, 256), this.d.picture('N_Water.png')]);
      if (water.ok) take(this.water, water);
      if (ripples) take(this.ripples, ripples);
    } catch (e) {
      console.error('the pictures of the sea could not be had', e); // it is a plain color then
    }
  }

  // ------------------------------------------------------------------ the ground

  /** The core's answer: the new tiles, and which to draw. */
  ground(ask: number, g: PreviewGround): void {
    if (ask !== this.asked) return; // of a start they have left
    this.asked = null;
    this.more = g.more;
    if (g.cuts?.length) {
      const all = g.cuts;
      this.cuts = Array.from({ length: all.length / CUT_LONG }, (_, i) => new THREE.BufferAttribute(all.slice(i * CUT_LONG, (i + 1) * CUT_LONG), 1));
    }
    const wet = new Set(g.wet);
    const own = ownFaces(g);
    let from = 0;
    let fromSea = 0;
    g.made.forEach((key, i) => {
      const many = g.points[i]!;
      const sea = wet.has(i) ? g.sea.slice(fromSea * 4, (fromSea + many) * 4) : null;
      this.tiles.set(key, this.tile(key, i, g, from, many, sea, own.get(i) ?? null));
      from += many;
      if (sea) fromSea += many;
    });
    const show: [Tile, number][] = [];
    for (let i = 0; i + 1 < g.show.length; i += 2) {
      const t = this.tiles.get(g.show[i]!);
      if (t) show.push([t, g.show[i + 1]!]);
    }
    for (const [t] of this.show) for (const m of [...t.grounds, ...t.seas]) m.visible = false;
    this.show = show;
    for (const [t, cut] of show) {
      t.used = this.picture;
      if (t.own) {
        withCut(t.own, cut, [t.grounds[0]!, t.seas[0]]);
        continue;
      }
      const index = this.cuts[cut];
      if (index) for (const m of [t.grounds[0]!, t.seas[0]]) m?.geometry.setIndex(index);
    }
    this.letGo();
  }

  /** The tile at `i` in `made`, whose `many` points begin at `from`. */
  private tile(key: number, i: number, g: PreviewGround, from: number, many: number, sea: Float32Array | null, own: OwnFaces | null): Tile {
    const look = this.looks[key >>> 28]!;
    const of = (a: Float32Array, each: number): Float32Array => a.slice(from * each, (from + many) * each);
    const at = new THREE.Vector3().fromArray(g.at, i * 3);
    const points = of(g.ground, 3);
    let reach = 0;
    for (let k = 0; k < points.length; k += 3) reach = Math.max(reach, Math.hypot(points[k]!, points[k + 1]!, points[k + 2]!));
    if (sea) for (let k = 0; k < sea.length; k += 4) reach = Math.max(reach, Math.hypot(sea[k]!, sea[k + 1]!, sea[k + 2]!));

    const land = new THREE.BufferGeometry();
    land.setAttribute('position', new THREE.BufferAttribute(points, 3));
    land.setAttribute('normal', new THREE.BufferAttribute(of(g.normal, 3), 3));
    land.setAttribute('uv', new THREE.BufferAttribute(of(g.uv, 2), 2));
    if (g.corners.length) land.setAttribute('corner', new THREE.BufferAttribute(of(g.corners, 3), 3));
    else land.setAttribute('lies', new THREE.BufferAttribute(of(g.lies, 1), 1));
    /** `i`: 0 with the far things, 1 among the ship. */
    const mesh = (geometry: THREE.BufferGeometry, material: THREE.ShaderMaterial, i: number): THREE.Mesh => {
      const m = new THREE.Mesh(geometry, material);
      m.position.copy(at);
      m.updateMatrix();
      m.matrixAutoUpdate = false;
      m.frustumCulled = false; // by `seen`: the camera's own ends too near
      m.raycast = () => undefined;
      m.visible = false;
      (i === 0 ? this.farWorld : this.inWorld).add(m);
      return m;
    };
    let seas: THREE.Mesh[] = [];
    if (sea && look.seas.length) {
      const water = new THREE.BufferGeometry();
      const all = new THREE.InterleavedBuffer(sea, 4);
      water.setAttribute('position', new THREE.InterleavedBufferAttribute(all, 3, 0));
      water.setAttribute('deep', new THREE.InterleavedBufferAttribute(all, 1, 3));
      seas = look.seas.map((m, i) => mesh(water, m, i));
      seas[1]!.renderOrder = NEAR_SEA;
    }
    const grounds = look.grounds.map((m, i) => mesh(land, m, i));
    grounds[1]!.renderOrder = NEAR_GROUND;
    return { key, at, reach, ground: points, sea: seas.length ? sea : null, own, grounds, seas, used: this.picture };
  }

  /** The tiles not drawn for the longest go once there are too many. */
  private letGo(): void {
    if (this.tiles.size <= KEPT_TILES) return;
    const shown = new Set(this.show.map(([t]) => t));
    const spare = [...this.tiles.values()].filter((t) => !shown.has(t)).sort((a, b) => a.used - b.used);
    for (const t of spare.slice(0, this.tiles.size - KEPT_TILES)) this.drop(t);
  }

  /** `last`: all of them go, and the index lists they share go with them. */
  private drop(t: Tile, last = false): void {
    this.tiles.delete(t.key);
    for (const m of [...t.grounds, ...t.seas]) m.removeFromParent();
    for (const m of [t.grounds[0]!, t.seas[0]]) {
      if (!m) continue;
      if (!last && !t.own) m.geometry.setIndex(null); // three would free it with the first tile that goes
      m.geometry.dispose();
    }
  }

  /** Asks for the ground as the eye sees it, one ask at a time. */
  private ask(eye: THREE.Vector3, height: number): void {
    if (this.asked !== null || !this.world) return;
    if (this.askedAt && !this.more && this.askedAt.distanceTo(eye) < Math.max(ASK_FT, height * ASK_SHARE)) return;
    this.asked = ++this.asks;
    this.askedAt = eye.clone();
    this.d.askGround(this.world, { ask: this.asked, eye: [eye.x, eye.y, eye.z], have: Uint32Array.from(this.tiles.keys()), most: this.tiles.size ? MORE_TILES : FIRST_TILES });
  }

  /** How high the eye is over the ground of globe `of` and its sea, by the point of the drawn tiles nearest to what is under it. */
  private below(of: number, eye: THREE.Vector3): Under | null {
    const { middle, globe } = this.looks[of]!;
    const up = eye.clone().sub(middle).normalize();
    const foot = up.clone().multiplyScalar(globe.radius).add(middle);
    // Of the tiles that may hold the foot, the point nearest to the line down.
    let found: { readonly tile: Tile; readonly k: number } | null = null;
    let near = Infinity;
    for (const [t] of this.show) {
      if (t.key >>> 28 !== of) continue;
      const by = foot.clone().sub(t.at);
      const down = by.dot(up);
      if (Math.abs(down) > globe.radius / 2 || by.lengthSq() - down * down > (t.reach + SLACK_FT) ** 2) continue;
      for (let k = 0; k * 3 < t.ground.length; k++) {
        const [a, b, c] = [t.ground[k * 3]! - by.x, t.ground[k * 3 + 1]! - by.y, t.ground[k * 3 + 2]! - by.z];
        const along = a * up.x + b * up.y + c * up.z;
        const off = a * a + b * b + c * c - along * along;
        if (off < near) [near, found] = [off, { tile: t, k }];
      }
    }
    if (!found) return null;
    const { tile: t, k } = found;
    const over = (a: Float32Array, i: number): number => up.dot(eye.clone().sub(t.at)) - (a[i]! * up.x + a[i + 1]! * up.y + a[i + 2]! * up.z);
    return { ground: over(t.ground, k * 3), sea: t.sea && t.sea[k * 4 + 3]! > 0 ? over(t.sea, k * 4) : null };
  }

  // ------------------------------------------------------------------ the picture

  /** How far the day's sky hides the stars where the eye is, 0 to 1, of the last picture. */
  day = 0;

  /** Before each picture. Gives what shows where nothing is drawn, in stored values: the sea from in it, else black. */
  draw(s: Shown): THREE.Vector3 {
    const { world } = this;
    const nothing = new THREE.Vector3();
    if (!world) return nothing;
    this.picture++;
    this.day = 0;
    this.inWorld.matrix.copy(matrixOf(s.lies)).invert();
    this.farWorld.matrix.copy(this.inWorld.matrix);
    this.farWorld.matrixWorldNeedsUpdate = this.inWorld.matrixWorldNeedsUpdate = true;
    const home = s.lies.turn.clone().invert();
    this.onAxes.quaternion.copy(home);

    const eyeAboard = new THREE.Vector3().setFromMatrixPosition(s.eye);
    const eye = eyeAboard.clone().applyQuaternion(s.lies.turn).add(s.lies.place);
    const looks = s.lies.turn.clone().multiply(new THREE.Quaternion().setFromRotationMatrix(s.eye));
    const forward = new THREE.Vector3(0, 0, -1).applyQuaternion(looks);
    const toWorld = new THREE.Matrix3().setFromMatrix4(new THREE.Matrix4().makeRotationFromQuaternion(looks));

    this.time.value = s.moment / 1_000;
    this.flow.value.set(this.time.value * SEA_FLOW_FT_S, 0, 0);

    // ---- the globes
    const heights = this.looks.map((l) => eye.distanceTo(l.middle) - l.globe.radius);
    const nearest = heights.indexOf(Math.min(...heights));
    const near = this.looks[nearest]!;
    // Between the stars there is no globe to go by, and nothing that a slow picture could be laid to.
    const seen = near.globe.radius / Math.max(1, heights[nearest]! + near.globe.radius) > LEAST_SEEN;
    if (!seen) this.keeper.skip();
    const wanted: Drawn = !world.planet ? BARE : seen ? this.keeper.next(s.at, this.d.planets(), this.d.clouds(), this.d.far.card.take()) : this.told ?? BARE;
    this.d.far.card.on = this.d.planets() === 'auto' && wanted.planets !== 'simple';
    const drawn = this.d.far.at(wanted);
    if (drawn !== wanted) this.keeper.held(s.at);
    const level = drawn.planets;
    const staged = seen && level !== 'simple';
    if (level !== this.told?.planets) for (const l of this.looks) l.ground?.level(level);
    this.told = drawn;
    this.ask(eye, Math.max(0, heights[nearest]!));
    const below = this.below(nearest, eye);
    let clear = Math.max(LEAST_CLEAR_FT, below ? Math.min(Math.abs(below.ground), Math.abs(below.sea ?? Infinity)) : heights[nearest]! - (world.planet ? PEAKS_FT : HILLS_FT));
    let dark = 1;
    let wet = false;
    const order = this.looks.map((_, i) => i).sort((a, b) => heights[b]! - heights[a]!);
    const cone = Math.atan(HALF_VIEW * Math.hypot(1, s.aspect));
    const body = s.above && s.body ? s.body.clone().applyQuaternion(s.lies.turn).add(s.lies.place) : null;
    order.forEach((i, rank) => {
      const l = this.looks[i]!;
      const here = l.place(eye, toWorld, s.above, body ? l.globe.radius - body.distanceTo(l.middle) : 0, i === nearest ? below : null);
      const away = heights[i]! + l.globe.radius;
      if (i === nearest) {
        // The day hides the stars (dasector.cpp:629-634).
        dark = here.wet ? 0 : Math.max(0, 1 - here.fill * here.airHere * 4);
        this.day = here.wet ? 0 : 1 - dark;
        if ((wet = here.wet)) nothing.copy(l.u.fogColor.value);
        this.fog.density = here.inShell ? l.u.fog.value : 0;
        this.fog.color.copy(l.u.fogColor.value);
      }
      l.order = GLOBES + rank * EACH_GLOBE;
      if (l.airMesh) {
        l.airMesh.visible = !here.wet && away < l.globe.radius * AIR_SEEN_RADII && !(s.above && here.inShell);
        l.airMesh.renderOrder = l.order;
      }
    });

    // That globe's haze is a pass then, by the depth of each pixel.
    if (staged) near.u.density.value = 0;

    // ---- their tiles: in the far pass all that may be seen, and again those near an eye outside
    const reach = this.inRoom ? 0 : Math.max(NEAR_FT, Math.min(NEAR_MOST_FT, this.shipReach(eyeAboard) + NEAR_FT / 3));
    const again = reach > clear;
    if (again && !staged) clear = Math.max(clear, NEAR_FT / 5); // what is nearer is drawn again
    this.farNear.value = Math.min(clear * CLEAR_SHARE, s.nearest ?? Infinity);
    this.look(s, near, nearest, { eye, looks, wet, seen });
    const drawnAgain = staged && again ? this.coloredAgain(s.lies, near, eye, wet, below) : null;
    for (const [t] of this.show) {
      const l = this.looks[t.key >>> 28]!;
      const to = t.at.clone().sub(eye);
      const away = to.length();
      const inView = l.globe.radius / Math.max(1, eye.distanceTo(l.middle)) > LEAST_SEEN && (away <= t.reach || to.angleTo(forward) < cone + Math.asin(Math.min(1, t.reach / away)));
      const nearShip = inView && again && away - t.reach < reach;
      // With a stage the far things' picture has the ground whole, with its air and shadows: it is to hide the ship and no more.
      const colored = drawnAgain === null || (t.seas.length > 0 && drawnAgain(t));
      t.grounds[1]!.material = colored ? l.grounds[1]! : this.depthOnly;
      t.grounds[1]!.renderOrder = colored ? NEAR_GROUND : NEAR_DEPTH;
      [t.grounds, t.seas].forEach((pair, i) => {
        if (!pair.length) return;
        // From space there is no water to draw: its globe has the sea in the ground.
        pair[0]!.visible = inView && (i === 0 || l.u.afar.value < 1);
        pair[0]!.renderOrder = l.order + 1 + i;
        pair[1]!.visible = nearShip && (i === 0 || colored);
      });
    }

    // ---- their clouds
    this.clouds?.follow(s.moment, this.looks.map((l, i) => ({ u: l.u, order: l.order + CLOUDS_AT, away: heights[i]! + l.globe.radius })), this.d.far.view, this.told);

    // ---- the stars
    this.d.sky.show(!wet, dark);
    this.d.sky.stars(home, world.stars.map((star) => this.starSeen(star, eye)));

    // ---- what shows that one flies
    const speed = s.goes.speed.clone().applyQuaternion(s.lies.turn);
    const stars = s.goes.tunnel > 0 ? this.d.sky.cube : null;
    this.tunnel.visible = stars !== null;
    if (stars) {
      const u = this.tunnel.material.uniforms;
      u.stars!.value = stars;
      u.shows!.value = s.goes.tunnel;
      u.turned!.value = s.goes.tunnelTurn;
      if (s.goes.speed.lengthSq() > 0) this.tunnel.quaternion.setFromUnitVectors(Z, s.goes.speed.clone().normalize());
    }
    // None in the tunnel (RenderWarpOrNebula, daunit.cpp:1735-1751).
    this.specks.next(s.moment, s.lies.place, speed, stars ? 0 : s.goes.specks);
    this.speckPoints.visible = this.specks.count > 0;
    if (this.specks.count) {
      this.speckData.clearUpdateRanges();
      this.speckData.addUpdateRange(0, this.specks.count * 4);
      this.speckData.needsUpdate = true;
      this.speckPoints.geometry.setDrawRange(0, this.specks.count);
      const map = this.pictures.texture('Asteroid.png', false);
      this.speckPoints.material.uniforms.map!.value = map;
      this.speckPoints.visible = map !== null;
    }
    const looksAboard = new THREE.Vector3(0, 0, -1).transformDirection(s.eye);
    this.glow.show({ sprites: [], streaks: this.trail?.next(s.moment, s.lies, s.goes.trail, looksAboard) ?? null, shield: null });
    return nothing;
  }

  /** What the passes go by, of the globe the eye is nearest to; it is there at `simple` too, for the clouds. */
  private look(s: Shown, near: GlobeLook, of: number, e: { readonly eye: THREE.Vector3; readonly looks: THREE.Quaternion; readonly wet: boolean; readonly seen: boolean }): void {
    const { far } = this.d;
    if (!e.seen) {
      far.view = null;
      return;
    }
    const way = (x: number, y: number, z: number): THREE.Vector3 => new THREE.Vector3(x, y, z).applyQuaternion(e.looks).applyMatrix3(near.own).normalize();
    const place = (p: THREE.Vector3): THREE.Vector3 => p.clone().sub(near.middle).applyMatrix3(near.own);
    const view: FarView = {
      moment: s.moment, of, globe: near.globe,
      eye: place(e.eye), light: place(s.above ? s.lies.place : e.eye),
      forward: way(0, 0, -1), right: way(1, 0, 0), up: way(0, 1, 0), tanHalf: new THREE.Vector2(HALF_VIEW * s.aspect, HALF_VIEW),
      near: this.farNear.value, sunWay: near.sunWay.clone().applyMatrix3(near.own).normalize(), sunColor: near.sunColor, wet: e.wet, above: s.above, shipReach: this.shipReach(new THREE.Vector3()),
    };
    fillAir(this.air, view, this.world!, near.u.starlight.value);
    far.view = view;
  }

  /**
   * With a stage: which tiles with a sea are drawn again among the ship in all their colors, ground and water, because something of the ship or of one who swims may show through the water. They have no cloud's shadow and no second air there, so they are as
   * few as can be. From under the sea all of them, as no pass has anything to do then.
   */
  private coloredAgain(lies: Lies, near: GlobeLook, eye: THREE.Vector3, wet: boolean, below: Under | null): (t: Tile) => boolean {
    if (wet) return () => true;
    const swims = below?.sea != null && below.sea < SWIM_FT;
    const b = this.d.box;
    let middle: THREE.Vector3 | null = null;
    let reach = 0;
    if (b) {
      const at = (k: number): THREE.Vector3 => new THREE.Vector3(...([0, 1, 2].map((i) => ((k >> i) & 1 ? b.max[i]! : b.min[i]!)) as [number, number, number])).applyQuaternion(lies.turn).add(lies.place);
      const corners = Array.from({ length: 8 }, (_, k) => at(k));
      if (corners.some((p) => p.distanceTo(near.middle) < near.globe.radius)) {
        middle = corners[0]!.clone().add(corners[7]!).multiplyScalar(0.5);
        reach = corners[0]!.distanceTo(corners[7]!) / 2;
      }
    }
    return (t) => (swims && t.at.distanceTo(eye) < t.reach + SWIM_FT) || (middle !== null && t.at.distanceTo(middle) < t.reach + reach);
  }

  /** The way to the sun of the system the ship is in, in the ship's frame: what its light goes by between two of the core's own. Null before there is a world. */
  sunWay(lies: Lies): THREE.Vector3 | null {
    if (!this.world) return null;
    const ways = this.world.stars.map((s) => new THREE.Vector3().fromArray(s.middle).sub(lies.place));
    const way = ways.reduce((a, b) => (b.lengthSq() < a.lengthSq() ? b : a));
    return way.normalize().applyQuaternion(lies.turn.clone().invert());
  }

  private readonly starColors = new WeakMap<object, readonly [number, number, number]>();
  private starSeen(star: PreviewWorld['stars'][number], eye: THREE.Vector3): SeenStar {
    let color = this.starColors.get(star);
    if (!color) this.starColors.set(star, (color = [star.color[0]! / 255, star.color[1]! / 255, star.color[2]! / 255]));
    const way = new THREE.Vector3().fromArray(star.middle).sub(eye);
    const away = Math.max(1, way.length());
    return { way: way.divideScalar(away), radius: star.radius / away, color };
  }

  /** How far the ship reaches from an eye in its frame. */
  private shipReach(eye: THREE.Vector3): number {
    const b = this.d.box;
    if (!b) return 0;
    return Math.hypot(...[eye.x, eye.y, eye.z].map((x, k) => Math.max(Math.abs(x - b.min[k]!), Math.abs(x - b.max[k]!))));
  }

  /** The page waits for the first picture, and draws none. */
  waits(t: number): void {
    this.keeper.waits(t);
  }

  /** What the first picture needs of the world is here: its ground. */
  get here(): boolean {
    return this.world !== null && this.show.length > 0;
  }

  /** The pictures begin only now: how long they took so far says nothing of the card. */
  beginPictures(): void {
    this.keeper.skip();
  }

  /** Everything goes. It is called after a `begin` that failed too, and must not throw. */
  end(): void {
    this.over = true;
    this.leaveWorld();
    this.takeOut(this.airPasses);
    this.d.far.air = null;
    this.group.removeFromParent();
    this.far.removeFromParent();
    this.glow.dispose();
    this.pictures.dispose();
    this.clearer.geometry.dispose();
    this.clearer.material.dispose();
    for (const m of [this.speckPoints, this.tunnel]) {
      m.geometry.dispose();
      m.material.dispose();
    }
    this.ball.dispose();
    for (const o of this.owned) o.dispose();
  }

  private leaveWorld(): void {
    for (const t of [...this.tiles.values()]) this.drop(t, true);
    this.show = [];
    this.cuts = [];
    for (const l of this.looks) l.dispose();
    this.looks = [];
    if (this.clouds) {
      this.takeOut(this.clouds.passes);
      this.clouds.group.removeFromParent();
      this.clouds.dispose();
      this.clouds = null;
    }
    this.d.far.view = null;
    this.world = null;
    this.asked = null;
    this.askedAt = null;
    this.more = false;
  }

  private takeOut(passes: readonly FarPass[]): void {
    const { far } = this.d;
    far.passes.splice(0, Infinity, ...far.passes.filter((p) => !passes.includes(p)));
  }

  private own<T extends { dispose(): void }>(o: T): T {
    this.owned.push(o);
    return o;
  }

  // ------------------------------------------------------------------ made once

  private makeSpecks(): THREE.Points<THREE.BufferGeometry, THREE.ShaderMaterial> {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.InterleavedBufferAttribute(this.speckData, 3, 0));
    g.setAttribute('shows', new THREE.InterleavedBufferAttribute(this.speckData, 1, 3));
    // SpriteSize.v.glsl and .f.glsl.
    const m = new THREE.ShaderMaterial({
      toneMapped: false, depthWrite: false, blending: THREE.CustomBlending, blendSrc: THREE.SrcAlphaFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
      uniforms: { map: { value: null }, focal: { value: 1 }, farNear: this.farNear },
      vertexShader: `uniform float focal;
uniform float farNear;
attribute float shows;
varying float vShows;
void main() {
	vec4 v = modelViewMatrix * vec4( position, 1.0 );
	gl_Position = projectionMatrix * v;
	${AROUND_DEPTH}
	gl_PointSize = - v.z > ${SPECK_NEAR_FT.toFixed(1)} ? ${SPECK_SIZE.toFixed(1)} / ( 0.2 * ( 3.0 - v.z ) ) * focal : 0.0;
	vShows = - v.z > ${SPECK_NEAR_FT.toFixed(1)} ? shows : 0.0;
}`,
      fragmentShader: `uniform sampler2D map;
varying float vShows;
void main() { gl_FragColor = texture2D( map, gl_PointCoord ) * vec4( 1.0, 1.0, 1.0, vShows ); }`,
    });
    const p = new THREE.Points(g, m);
    p.frustumCulled = false;
    p.renderOrder = SPECKS;
    p.visible = false;
    return p;
  }

  /** WarpTunnel.v.glsl and .f.glsl: the baked stars on a ball round the ship, drawn past it from the bow to the stern, blue ahead and red behind. */
  private makeTunnel(): THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial> {
    const m = new THREE.ShaderMaterial({
      toneMapped: false, depthWrite: false, side: THREE.BackSide, blending: THREE.CustomBlending, blendSrc: THREE.SrcAlphaFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
      uniforms: { stars: { value: null }, shows: { value: 0 }, turned: { value: 0 }, farNear: this.farNear },
      vertexShader: `uniform float farNear;
varying vec3 vWay;
void main() {
	vWay = position;
	gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );
	${AROUND_DEPTH}
}`,
      fragmentShader: `uniform samplerCube stars;
uniform float shows;
uniform float turned;
varying vec3 vWay;
void main() {
	vec3 p = normalize( vWay );
	vec3 n = cross( p, vec3( 0.0, 0.0, 1.0 ) );
	n = dot( n, n ) > 1e-8 ? normalize( n ) : vec3( 1.0, 0.0, 0.0 );
	// About n, which p stands square on.
	vec3 at = p * cos( turned ) + cross( n, p ) * sin( turned );
	vec3 shift = p.z > 0.0 ? mix( vec3( 1.0 ), vec3( 0.0, 0.0, 1.0 ), p.z ) : mix( vec3( 1.0 ), vec3( 1.0, 0.0, 0.0 ), - p.z );
	gl_FragColor = vec4( textureCube( stars, at ).rgb * shift, shows );
}`,
    });
    const mesh = new THREE.Mesh(new THREE.SphereGeometry(1, 32, 32), m);
    mesh.scale.setScalar(TUNNEL_FT);
    mesh.frustumCulled = false;
    mesh.renderOrder = TUNNEL;
    mesh.visible = false;
    return mesh;
  }
}

/**
 * The depth of what is round the ship itself, the tunnel and the specks, in the far pass (GLSL). That pass's near plane goes out with the
 * ground, and is past them within two seconds of warp: what is nearer than it lies right behind it then, so that it isn't cut off.
 */
export const AROUND_DEPTH = 'gl_Position.z = max( gl_Position.w - 2.0 * farNear, - 0.9999 * gl_Position.w );';
const Z = new THREE.Vector3(0, 0, 1);
/** What there is without a planet of the game's. */
const BARE: Drawn = Object.freeze({ planets: 'simple', clouds: 'old' });
/** From the eye to the picture, in pixels, of the window the game sizes its sprites for (ship-glow.ts). */
const WINDOW_FOCAL = 720 / Math.tan(Math.PI / 6);
/** The near plane of the far pass lies at this share of the way to the nearest ground, and never nearer than the least. */
const CLEAR_SHARE = 0.4;
const LEAST_CLEAR_FT = 4;
/** The highest hill, before the ground is there. */
const HILLS_FT = 700;
/** The same on the game's own land, with room to spare. */
const PEAKS_FT = 6_000;
/** An eye so low over the sea may have a swimmer before it. */
const SWIM_FT = 60;
/** An eye outside sees at least so far of the ground among the ship, and at most so far. */
const NEAR_FT = 300;
const NEAR_MOST_FT = 30_000;
const SLACK_FT = 10;
/** 0 to 1 as smoothstep has it. */
const smooth = (x: number): number => {
  const t = Math.min(1, Math.max(0, x));
  return t * t * (3 - 2 * t);
};

/** The faces of their own that new tiles have, by the tile's place in `made`. */
function ownFaces(g: PreviewGround): Map<number, OwnFaces> {
  const parts = new Map<number, { sides: number; cut: number; faces: Uint16Array }[]>();
  let from = 0;
  for (let k = 0; k + 3 < g.parts.length; k += 4) {
    const [tile, sides, cut, long] = g.parts.subarray(k, k + 4) as unknown as [number, number, number, number];
    const of = parts.get(tile) ?? [];
    of.push({ sides, cut, faces: g.faces.slice(from, (from += long)) });
    parts.set(tile, of);
  }
  return new Map(
    [...parts].map(([tile, of]) => {
      const all = of.reduce((n, p) => n + p.faces.length, 0);
      return [tile, { parts: of, index: new THREE.BufferAttribute(new Uint16Array(all), 1), cut: -1 }];
    }),
  );
}

function withCut(own: OwnFaces, cut: number, meshes: readonly (THREE.Mesh | undefined)[]): void {
  if (own.cut === cut) return;
  own.cut = cut;
  let n = 0;
  for (const p of own.parts) {
    if ((cut & p.sides) !== p.cut) continue;
    (own.index.array as Uint16Array).set(p.faces, n);
    n += p.faces.length;
  }
  own.index.needsUpdate = true;
  for (const m of meshes) {
    m?.geometry.setIndex(own.index);
    m?.geometry.setDrawRange(0, n);
  }
}
