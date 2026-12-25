// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Another ship that stands in the world of the running one, drawn from a record made off the page (shared/ship-picture.ts, worker/ship-picture.ts).
//
// **What the two ships share:** the face shader and its light (PaintedMaterial `aboard`: the sun, the suit's lamp), the light outside, every library texture and every effect's frames, which are the view's own and held once. The other ship's own are its
// numbers, its palette's images, and a material a look.
//
// **What it costs:** a draw for each look and light, some tens, where the running ship has one for each part. What its rooms hold is drawn from near by alone, as in the game, and is not even sent to the card before. Its numbers go to the card a
// share at each picture and are let go here once they are there, so that neither the page's memory nor any one picture has to bear them whole.
import * as THREE from 'three';
import { VIEW_COLOURS } from '../theme';
import type { PictureMesh, ShipPicture } from '../../shared/ship-picture';
import { GLOW_ATTRIBUTE } from '../view/game-light';
import { SHINE_ATTRIBUTE } from '../view/designer-light';
import { EFFECT_INT_ATTRIBUTE, EFFECT_UV_ATTRIBUTE, PAINT_ATTRIBUTE, PaintedMaterial } from '../view/painted-material';
import { RoomLight, ROOM_GLOW_ATTRIBUTE, ROOM_LIGHT_ATTRIBUTE, ROOM_UP_ATTRIBUTE, takeLight } from '../view/room-light';
import { alphaKindOf, blendsOf, DISCARD_ALPHA, runOfFace, type AlphaKind, type ShipScene } from '../view/ship-scene';
import type { PreviewPose } from '../../shared/preview-protocol';
import { threeOf } from './between';
import { shownState } from './ship-running';

/** Corners that go to the card in one picture, some 5 MB. */
const CORNERS_A_PICTURE = 100_000;
/** Its rooms are seen from no farther than its box is across and this (dasc.cpp:9156-9163: 250 m). */
const INSIDE_FT = 250 * 3.280839895013123;
/** Retracted (AuScLandingGear, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h). */
const GEAR_UP = 10;
/** An image is looked through for its alpha at this size at the most. */
const LOOKED_AT_PX = 256;

/** The lights are kept from one ship to the next: three frees a buffer with a geometry that holds it, and no geometry may be let go with a shared one. */
const pool: RoomLight[] = [];

/** The card has the numbers now, and the page needn't. `count` stays as it is, which is all three asks after that. */
function letGo(this: THREE.BufferAttribute): void {
  this.array = this.array.slice(0, 0);
}

/** What of the world's its shader reads besides PaintedMaterial's own. */
interface OfPlace {
  /** The near plane of the far things, 0 while it is drawn among the running ship. */
  readonly farNear: THREE.IUniform<number>;
  /** Its own way up, as the eye has it: the ambient light comes from there. */
  readonly up: THREE.IUniform<THREE.Vector3>;
  /** The fog's color, and in the fourth how thick it is, a foot. */
  readonly fog: THREE.IUniform<THREE.Vector4>;
}

/** The running ship's face shader, with another way up, the far things' projection, and the fog that lies between. */
class FarPaint extends PaintedMaterial {
  constructor(place: OfPlace, parameters: THREE.MeshLambertMaterialParameters) {
    super(parameters);
    this.aboard = true;
    const compile = this.onBeforeCompile;
    this.onBeforeCompile = (shader, renderer) => {
      compile.call(this, shader, renderer);
      Object.assign(shader.uniforms, { alUp: place.up, farNear: place.farNear, farFog: place.fog });
      shader.vertexShader = swap(swap(shader.vertexShader, 'void main() {', 'uniform float farNear;\nvoid main() {'), '#include <logdepthbuf_vertex>', '\tif ( farNear > 0.0 ) gl_Position.z = gl_Position.w - 2.0 * farNear;\n#include <logdepthbuf_vertex>');
      shader.fragmentShader = swap(swap(shader.fragmentShader, 'void main() {', 'uniform vec4 farFog;\nvoid main() {'), 'gameLit = aboardDither( gameLit );', 'float farOff = length( vEyeP ) * farFog.w;\ngameLit = aboardDither( mix( farFog.rgb, gameLit, exp( - farOff * farOff ) ) );');
      // What three puts here on the canvas; into a target of a picture's own it would put nothing (far-stage.ts).
      shader.fragmentShader = swap(shader.fragmentShader, '#include <colorspace_fragment>', 'gl_FragColor = sRGBTransferOETF( gl_FragColor );');
    };
  }
  override customProgramCacheKey(): string {
    return `${super.customProgramCacheKey()}-far`;
  }
}
function swap(src: string, find: string, put: string): string {
  if (!src.includes(find)) throw new Error(`FarPaint: the face shader no longer holds ${JSON.stringify(find)}`);
  return src.replace(find, put);
}

/** One look: its material, and whether what it shows is here. */
interface Worn {
  readonly material: FarPaint;
  readonly meshes: THREE.Mesh[];
  readonly effect: number;
  /** A decal, which is blended by its picture's alpha. */
  readonly decal: boolean;
  /** Its picture as far as it is known; null while it is on its way. */
  readonly shown: () => { readonly map: THREE.Texture; readonly alpha: AlphaKind | null } | null;
  settled: boolean;
}

/** The order among the far things (flying.ts: the globes are from -70 on, the specks at -30, and the depth is cleared at -20). */
const FAR_ORDER = -45;
/** Among the running ship: with its own parts; what is seen through after the ground that is drawn among them (flying.ts, at 1), and before the ship's own windows, which three keeps for the last. */
const NEAR_ORDER = 0;
const NEAR_SEEN_THROUGH = 1.2;

export class OtherShip {
  /** In its own frame. */
  readonly group = new THREE.Group();
  private readonly looks: Worn[];
  private readonly inner = new Set<THREE.Mesh>();
  /** Of one that moves: each turret's and gear's meshes, and how they stand now. */
  private readonly apart = new Map<number, { readonly mesh: THREE.Mesh; readonly of: PictureMesh }[]>();
  private readonly poses = new Map<number, PreviewPose>();
  private readonly gear = new Map<number, number>();
  private waiting: { readonly mesh: THREE.Mesh; readonly of: PictureMesh }[];
  private readonly images = new Map<number, { map: THREE.Texture; alpha: AlphaKind } | 'failed' | null>();
  private readonly textures: THREE.Texture[] = [];
  private ordered: number | null = null;
  private over = false;

  /** All of the record but its meshes, which are let go one by one. */
  private readonly picture: Omit<ShipPicture, 'meshes'>;

  constructor({ meshes, ...picture }: ShipPicture, private readonly scene: ShipScene, private readonly outside: RoomLight, private readonly place: OfPlace) {
    this.picture = picture;
    this.group.name = 'other ship';
    this.group.matrixAutoUpdate = false;
    picture.slots.forEach((s, slot) => {
      if (s.image) void this.decode(slot, s.image);
    });
    const own = picture.own.map((o) => {
      const t = new THREE.DataTexture(o.px, o.w, o.h, THREE.RGBAFormat, THREE.UnsignedByteType);
      t.flipY = true;
      t.colorSpace = THREE.SRGBColorSpace;
      t.wrapS = o.clampU ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
      t.wrapT = o.clampV ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
      t.generateMipmaps = o.mipmaps;
      t.minFilter = o.mipmaps ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
      t.magFilter = THREE.LinearFilter;
      t.needsUpdate = true;
      this.textures.push(t);
      return { map: t, alpha: alphaKindOf(o.px) };
    });
    this.looks = picture.looks.map((l) => {
      const material = new FarPaint(place, {
        color: VIEW_COLOURS.part,
        opacity: Math.min(1, Math.max(0, l.opacity)),
        side: l.own !== null && !l.decal ? THREE.DoubleSide : THREE.FrontSide,
        ...(l.decal ? { polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1, depthFunc: THREE.LessEqualDepth } : {}),
      });
      material.selfIllumination = Math.min(1, Math.max(0, l.glow));
      material.effect = l.effect !== 0;
      const worn: Worn = { material, meshes: [], effect: l.effect, decal: l.decal, shown: l.own !== null ? () => own[l.own!] ?? null : () => this.slot(l.slot), settled: false };
      this.dress(worn);
      return worn;
    });
    while (pool.length < picture.lights.length) pool.push(new RoomLight());
    picture.lights.forEach((l, i) => pool[i]!.set(l.ambient ?? [0, 0, 0], l.sunsBlocked, l.glow));
    this.waiting = meshes.map((of) => {
      const look = this.looks[of.look]!;
      const mesh = new THREE.Mesh(new THREE.BufferGeometry(), look.material);
      mesh.raycast = () => undefined;
      mesh.matrixAutoUpdate = false;
      mesh.visible = false;
      look.meshes.push(mesh);
      if (of.inner) this.inner.add(mesh);
      if (of.part) {
        const list = this.apart.get(of.part.id) ?? [];
        list.push({ mesh, of });
        this.apart.set(of.part.id, list);
      }
      this.group.add(mesh);
      return { mesh, of };
    });
  }

  /**
   * Before each picture: `away` feet from the eye to its middle; `among`: it is drawn among the running ship and not with the far things.
   */
  draw(away: number, among: boolean): void {
    const within = away < this.picture.across + INSIDE_FT;
    let room = CORNERS_A_PICTURE;
    this.waiting = this.waiting.filter((w) => {
      if (room <= 0 || (w.of.inner && !within)) return true;
      room -= w.of.corners;
      this.fill(w.mesh, w.of);
      return false;
    });
    for (const m of this.inner) m.visible = within && m.userData.filled === true && m.userData.away !== true;
    for (const l of this.looks) {
      if (!l.settled) this.dress(l);
      if (l.effect) l.material.effectMap = this.scene.effectFrame(l.effect);
    }
    const order = among ? NEAR_ORDER : FAR_ORDER;
    if (order === this.ordered) return;
    this.ordered = order;
    for (const l of this.looks) this.putInOrder(l);
  }

  /** A turret stands so from now on. */
  pose(p: PreviewPose): void {
    this.poses.set(p.part, p);
    for (const m of this.apart.get(p.part) ?? []) if (m.mesh.userData.filled === true) this.turn(m.mesh, m.of);
  }

  /** A gear is in this state from now on: it shows that state's faces at once. */
  lower(part: number, state: number): void {
    this.gear.set(part, state);
    for (const m of this.apart.get(part) ?? []) if (m.mesh.userData.filled === true) this.show(m.mesh, m.of);
  }

  /** The camera's own end is nearer than a target may stand: then nothing is left out by it. */
  set culled(on: boolean) {
    for (const l of this.looks) for (const m of l.meshes) m.frustumCulled = on;
  }

  /** It must not throw. */
  dispose(): void {
    this.over = true;
    this.group.removeFromParent();
    for (const l of this.looks) {
      for (const m of l.meshes) {
        takeLight(m.geometry, null);
        m.geometry.dispose();
      }
      l.material.dispose();
    }
    for (const t of this.textures) {
      t.dispose();
      if (typeof ImageBitmap !== 'undefined' && t.image instanceof ImageBitmap) t.image.close();
    }
    this.waiting = [];
  }

  /** The numbers of a mesh, which three sends to the card as it is drawn first. */
  private fill(mesh: THREE.Mesh, of: PictureMesh): void {
    const g = mesh.geometry;
    const put = (name: string, a: THREE.TypedArray, each: number, whole = false): void => {
      const at = new THREE.BufferAttribute(a, each, whole);
      at.onUpload(letGo);
      g.setAttribute(name, at);
    };
    if (of.part?.faces) {
      // A turret's are posed again and again: the record keeps them as they stand at rest.
      g.setAttribute('position', new THREE.BufferAttribute(of.position.slice(), 3));
      g.setAttribute('normal', new THREE.BufferAttribute(of.normal.slice(), 4, true));
    } else {
      put('position', of.position, 3);
      put('normal', of.normal, 4, true);
    }
    put('uv', of.uv, 2);
    put(PAINT_ATTRIBUTE, of.paint, 4, true);
    put(GLOW_ATTRIBUTE, of.glow, 4, true);
    put(SHINE_ATTRIBUTE, of.shine, 2);
    if (of.effectUv && of.effectInt) {
      put(EFFECT_UV_ATTRIBUTE, of.effectUv, 2);
      put(EFFECT_INT_ATTRIBUTE, of.effectInt, 1);
    }
    // A gun that swings goes past the ball of its faces at rest.
    g.boundingSphere = new THREE.Sphere(new THREE.Vector3(of.ball[0], of.ball[1], of.ball[2]), of.ball[3] * (of.part?.faces ? 3 : 1));
    const own = pool[of.light]!;
    g.setAttribute(ROOM_LIGHT_ATTRIBUTE, (this.picture.lights[of.light]!.ambient ? own : this.outside).light);
    g.setAttribute(ROOM_GLOW_ATTRIBUTE, own.glow);
    g.setAttribute(ROOM_UP_ATTRIBUTE, own.up);
    mesh.userData.filled = true;
    mesh.visible = true;
    if (of.part) {
      this.turn(mesh, of);
      this.show(mesh, of);
    }
  }

  /** The faces of a turret placed as its pose has them, run by run of the stored faces (view/ship-scene.ts placedRuns), corners and normals alike. */
  private turn(mesh: THREE.Mesh, of: PictureMesh): void {
    const p = of.part && this.poses.get(of.part.id);
    const faces = of.part?.faces;
    if (!p || !faces) return;
    const moves = p.matrices.map((m) => threeOf(m));
    const turns = moves.map((m) => new THREE.Matrix3().setFromMatrix4(m));
    const position = mesh.geometry.getAttribute('position') as THREE.BufferAttribute;
    const normal = mesh.geometry.getAttribute('normal') as THREE.BufferAttribute;
    const at = position.array as Float32Array;
    const way = normal.array as Int16Array;
    const v = new THREE.Vector3();
    for (let i = 0; i < of.corners; i++) {
      const run = runOfFace(p.starts, faces[Math.floor(i / 3)]!);
      v.fromArray(of.position, i * 3).applyMatrix4(moves[run]!).toArray(at, i * 3);
      v.set(of.normal[i * 4]!, of.normal[i * 4 + 1]!, of.normal[i * 4 + 2]!).applyMatrix3(turns[run]!);
      way[i * 4] = Math.round(v.x);
      way[i * 4 + 1] = Math.round(v.y);
      way[i * 4 + 2] = Math.round(v.z);
    }
    position.needsUpdate = true;
    normal.needsUpdate = true;
  }

  /** A gear's faces of the state that shows now, and no other (ship-running.ts `shownState`). Until a state is told, it is up. */
  private show(mesh: THREE.Mesh, of: PictureMesh): void {
    if (!of.part || of.part.state === null) return;
    const drawn = new Set(this.picture.moves?.gear.find((g) => g.part === of.part!.id)?.drawn);
    const away = shownState({ kind: 'gear', drawn }, this.gear.get(of.part.id) ?? GEAR_UP) !== of.part.state;
    mesh.userData.away = away;
    mesh.visible = !away;
  }

  // ---------------------------------------------------------- what its faces show

  /** The look takes its picture if that is here, and is blended by it, as ShipScene.setAlpha has it. */
  private dress(l: Worn): void {
    const now = l.shown();
    const m = l.material;
    if (!now && m.map) return;
    l.settled = now !== null && now.alpha !== null;
    const seen = blendsOf(m.opacity, l.decal, now?.alpha ?? null);
    m.map = now?.map ?? null;
    m.color.set(now ? VIEW_COLOURS.textureTint : VIEW_COLOURS.part);
    m.alphaTest = now ? DISCARD_ALPHA * m.opacity : 0;
    // Not `transparent`: three draws all such after the running ship, whose depth would be compared with one of the other projection.
    m.blending = seen ? THREE.CustomBlending : THREE.NormalBlending;
    m.blendSrc = THREE.SrcAlphaFactor;
    m.blendDst = THREE.OneMinusSrcAlphaFactor;
    m.blendSrcAlpha = THREE.ZeroFactor;
    m.blendDstAlpha = THREE.OneFactor;
    m.depthWrite = !seen;
    m.needsUpdate = true;
    this.putInOrder(l);
  }

  /** What is seen through comes after the rest of it, and a decal after what it lies on. */
  private putInOrder(l: Worn): void {
    const from = this.ordered ?? FAR_ORDER;
    const order = l.material.depthWrite ? from + (l.material.polygonOffset ? 0.1 : 0) : from === NEAR_ORDER ? NEAR_SEEN_THROUGH : from + 0.2;
    for (const m of l.meshes) m.renderOrder = order;
  }

  /** What a palette slot shows now; null while that is on its way. */
  private slot(slot: number): { readonly map: THREE.Texture; readonly alpha: AlphaKind | null } | null {
    const s = this.picture.slots[slot];
    if (!s) return null;
    const image = this.images.get(slot);
    if (image && image !== 'failed') return image;
    if (s.image && image !== 'failed') return null;
    return s.library === null ? null : this.scene.libraryTexture(s.library);
  }

  /** The image as the running ship's are read (viewport.ts BrowserTextures): off the page, its bottom row first. Its alpha is looked up in a small copy with no colors mixed, as a large one read back would hold a picture up. */
  private async decode(slot: number, png: Uint8Array): Promise<void> {
    this.images.set(slot, null);
    const blob = new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' });
    const as = { colorSpaceConversion: 'none', premultiplyAlpha: 'none', imageOrientation: 'flipY' } as const;
    try {
      const whole = await createImageBitmap(blob, as);
      const [w, h] = [Math.min(LOOKED_AT_PX, whole.width), Math.min(LOOKED_AT_PX, whole.height)];
      const small = await createImageBitmap(whole, { resizeWidth: w, resizeHeight: h, resizeQuality: 'pixelated', premultiplyAlpha: 'none' });
      const g = new OffscreenCanvas(w, h).getContext('2d', { willReadFrequently: true });
      g?.drawImage(small, 0, 0);
      const alpha = g ? alphaKindOf(g.getImageData(0, 0, w, h).data) : 'opaque';
      small.close();
      if (this.over) return whole.close();
      const map = new THREE.Texture(whole);
      map.flipY = false;
      map.premultiplyAlpha = false;
      map.colorSpace = THREE.SRGBColorSpace;
      map.wrapS = map.wrapT = THREE.RepeatWrapping;
      map.needsUpdate = true;
      this.textures.push(map);
      this.images.set(slot, { map, alpha });
    } catch {
      this.images.set(slot, 'failed'); // its library texture shows in its place, as in the game
    }
  }
}
