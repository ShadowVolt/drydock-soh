// SPDX-License-Identifier: MIT
// The design drawn as the game's designer draws it: which parts, which side of each triangle, and each face's texture
// (its palette slot's image or library texture), paint, opacity and glow. It asks for the arrays that draw a part
// (shared/questions, drawPart) and never reads its faces. No DOM: textures come from a TextureSource (the browser one
// lives with the viewport), so this module runs in Node for tests.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { PART_CHANGED, type ChangeRecord, type DrawArrays } from '@drydock-soh/core-rs';
import { VIEW_COLOURS } from '../theme';
import { drawnNormal } from '../../shared/drawn-triangles';
import { DisplayModes, type DisplayState, type WireSource } from './display-modes';
import { wireIndex, type WireEdges } from '../../shared/wire-edges';
import { OnlyTexture, type FaceRun, type GlassOwner, type LitFaces } from './only-texture';
import { EFFECT_INT_ATTRIBUTE, EFFECT_UV_ATTRIBUTE, PAINT_ATTRIBUTE, PaintedMaterial } from './painted-material';
import { GLOW_ATTRIBUTE } from './game-light';
import { LiveTiles } from './live-tiles';
import { SHINE_ATTRIBUTE } from './designer-light';
import { takeLight, type RoomLight } from './room-light';
import { questions } from '../../shared/questions';
import { ownBox } from './part-rows';
import { drawnParts, partFaces, type ShownFaces } from '../../shared/view-faces';
import { sameImages } from './scene-diff';
import type { FoldCut } from './fold-preview';
import { AT_REST, type ShipCondition } from '../../shared/ship-condition';
import type { IconParts, PictureSet, SketchMiss } from './own-textures';

export { drawnNormal, drawnParts, partFaces, type ShownFaces };

export type Box = { min: api.Vec3; max: api.Vec3 };

/**
 * What a face looks like here: its palette slot, its opacity and its glow (self-illumination); `own`, the key of the
 * part's own picture when it covers the face (api.ownPicture), with the part that shows it; `decal`, a Decal part's or
 * drawn as the designer draws its own-texture decals: with a polygon offset and GL_LEQUAL so it wins on the face it sits on, and
 * always blended by its picture's alpha.
 */
export interface FaceLook {
  slot: number;
  opacity: number;
  glow: number;
  own?: { key: string; part: number } | null;
  decal?: boolean;
  /** The surface effect the face shows a frame of, 0 for none: faces split by it, one material per effect. */
  effect?: number;
}

/** Where a face's corners lie, triangle by triangle. */
export interface FacePlaces {
  readonly tris: readonly (readonly { readonly pos: api.Vec3 }[])[];
}

/** What the drawing questions are asked of: they read the design alone. */
const drawing = (design: api.Design) => ({ design, companion: api.EMPTY_COMPANION });

/**
 * A drawing for setStatePreview; `wire`, asked only in wireframe, gives the state's own seam lines (questions.wireEdges). `state`: the
 * stored state whose faces these are; left out, they are numbered as the part's own drawing has them.
 */
export type StateDrawing = DrawArrays & { readonly wire?: () => WireEdges | null; readonly state?: number };

/**
 * Which faces of its meshes the view's `n` faces of part `id` are, as runs: one for most parts, one a state for a turret. Asked of the
 * first and the last face alone where those say it.
 */
function runsOfFaces(d: api.Design, id: number, n: number): FaceRun[] {
  if (n === 0) return [];
  const ask = (faces: readonly number[]) => questions.drawnFaces(drawing(d), id, faces);
  const [first, last] = ask([0, n - 1]);
  if (first && last && first.state === last.state && last.face - first.face === n - 1) return [{ at: 0, state: first.state ?? -1, face: first.face }];
  const out: FaceRun[] = [];
  ask(Array.from({ length: n }, (_, i) => i)).forEach((x, at) => {
    const was = out[out.length - 1];
    const state = x ? (x.state ?? -1) : NaN; // no state is NaN, so nothing names a face the core doesn't know
    const face = x?.face ?? 0;
    if (was && Object.is(was.state, state) && (!x || face - was.face === at - was.at)) return;
    out.push({ at, state, face });
  });
  return out;
}

/** The run (by index) that stored face `face` is in, given each run's first face, in rising order. */
export function runOfFace(starts: readonly number[], face: number): number {
  let i = starts.length - 1;
  while (i > 0 && face < starts[i]!) i--;
  return i;
}

/**
 * Drawing `from` with runs of its part's stored faces placed: the faces from `starts[i]` on are moved by `matrices[i]`
 * (row by row, rigid). For setStatePreview: corners and normals are new arrays and all else is `from`'s, so a drag's
 * next one takes the same buffers.
 */
export function placedRuns(from: StateDrawing, starts: readonly number[], matrices: readonly api.Mat4[]): StateDrawing {
  const position = new Float32Array(from.position.length);
  const normal = new Float32Array(from.normal.length);
  const moves = matrices.map((m) => new THREE.Matrix4().set(...(m as unknown as Parameters<THREE.Matrix4['set']>)));
  const turns = moves.map((m) => new THREE.Matrix3().setFromMatrix4(m));
  const v = new THREE.Vector3();
  for (let i = 0; i < position.length; i += 3) {
    const run = runOfFace(starts, from.drawnToFace[Math.floor(i / 9)]!);
    v.fromArray(from.position, i).applyMatrix4(moves[run]!).toArray(position, i);
    v.fromArray(from.normal, i).applyMatrix3(turns[run]!).toArray(normal, i);
  }
  return { ...from, position, normal };
}

// ------------------------------------------------------------------ geometry

const lookKey = (l: FaceLook): string => `${l.slot}|${l.opacity}|${l.glow}|${l.own?.key ?? ''}|${l.decal ? 1 : 0}|${l.effect ?? 0}`;

/**
 * Where the drawn buffer came from: `drawnToPoint[v]` is drawn vertex v's welded point (an index into the points of the
 * part's welded view) and `drawnToFace[t]` drawn triangle t's stored face. The buffer is grouped by look, so a
 * raycast's triangle index is never a face index; picking goes through these.
 */
export interface DrawnMaps {
  readonly drawnToPoint: Int32Array;
  readonly drawnToFace: Int32Array;
  /** Drawn triangle t's index among its stored face's triangles (every stored one counted, drawable or not). */
  readonly drawnToTri: Int32Array;
  /** How many stored triangles each shown face holds: with drawnToTri, where a stored triangle is drawn (wire-edges.ts). */
  readonly triCounts: Uint32Array;
}

/** Whether part `id` is a Decal part. */
function isDecal(d: api.Design, id: number): boolean {
  const p = api.getPart(d, id);
  return p !== undefined && p !== null && api.partTypeName(p.type) === 'Decal';
}

/** The looks of a drawing's groups, a material each. `own`: the picture the faces marked own show; `decal`: every face is one. */
function looksOf(a: DrawArrays, o: { own?: { key: string; part: number } | null; decal?: boolean }): FaceLook[] {
  return a.groups.map((g) => ({
    slot: g.slot,
    opacity: g.opacity,
    glow: g.glow,
    ...(g.effect ? { effect: g.effect } : {}),
    ...(o.own && g.own ? { own: o.own } : {}),
    ...(o.decal ? { decal: true } : {}),
  }));
}

/** The arrays of a drawing by the attribute each is, with its numbers a corner. */
const attributesOf = (a: DrawArrays): readonly (readonly [string, Float32Array, number])[] => [
  ['position', a.position, 3],
  ['normal', a.normal, 3],
  ['uv', a.uv, 2],
  [PAINT_ATTRIBUTE, a.paint, 4],
  [GLOW_ATTRIBUTE, a.glow, 3],
  [SHINE_ATTRIBUTE, a.shine, 2],
  [EFFECT_UV_ATTRIBUTE, a.effectUv, 2],
  [EFFECT_INT_ATTRIBUTE, a.effectInt, 1],
];

/**
 * A drawing as one geometry with a group per look (`looks[i]` is group i's material index), and its drawn maps. The
 * geometry takes the arrays themselves, no copy.
 *
 * `toPoint` gives drawnToPoint. It needs the part welded, so it is asked the first time the map is read: loading a design
 * welds no part.
 */
export function partGeometry(
  a: DrawArrays,
  o: { own?: { key: string; part: number } | null; decal?: boolean; toPoint?: () => Int32Array | null } = {},
): { geometry: THREE.BufferGeometry; looks: FaceLook[]; maps: DrawnMaps; themed: number } {
  const geometry = new THREE.BufferGeometry();
  a.groups.forEach((g, i) => geometry.addGroup(g.start, g.count, i));
  for (const [name, array, size] of attributesOf(a)) geometry.setAttribute(name, new THREE.BufferAttribute(array, size));
  geometry.computeBoundingBox();
  geometry.computeBoundingSphere();
  let toPoint: Int32Array | null = null;
  const maps: DrawnMaps = {
    drawnToFace: a.drawnToFace,
    drawnToTri: a.drawnToTri,
    triCounts: a.triCounts,
    get drawnToPoint(): Int32Array {
      return (toPoint ??= o.toPoint?.() ?? new Int32Array(0));
    },
  };
  return { geometry, looks: looksOf(a, o), maps, themed: a.themed };
}

/** Whether two drawings differ in their numbers alone: as many corners, in the same groups with the same looks. */
const sameGroups = (a: DrawArrays, b: DrawArrays): boolean =>
  a.position.length === b.position.length &&
  a.groups.length === b.groups.length &&
  a.groups.every((g, i) => {
    const h = b.groups[i]!;
    return g.start === h.start && g.count === h.count && g.slot === h.slot && g.opacity === h.opacity && g.glow === h.glow && g.own === h.own && g.effect === h.effect;
  });

/** The parts of `r` that draw otherwise than before: one whose header alone changed (hidden, locked, in another group) doesn't. */
const redrawn = (r: ChangeRecord): number[] => [...r.changed].filter((_, i) => (r.what[i]! & ~PART_CHANGED.header) !== 0);

/** The parts drawn otherwise by one answer of the looker's than by another: their faces, or the picture on them. */
function lookedOther(was: ShipDrawing | null, now: ShipDrawing | null): Set<number> {
  const out = new Set<number>();
  if (was === now) return out;
  for (const id of [...(was?.other ?? []), ...(now?.other ?? [])]) if (was?.other.has(id) !== now?.other.has(id)) out.add(id);
  for (const id of [...(was?.pictures.keys() ?? []), ...(now?.pictures.keys() ?? [])]) if (was?.pictures.get(id) !== now?.pictures.get(id)) out.add(id);
  return out;
}
/** Whether `key` is of a screen that the look "As in game" draws itself. */
const isLive = (key: string): boolean => key.startsWith('live:');

// ------------------------------------------------------------------ the scene

/**
 * Turns a palette slot's PNG into a texture, and gives library textures by id. The browser one decodes an image with
 * its bottom row at v = 0, as the game uploads it. Null when it can't. clear() drops (and disposes) the images it holds;
 * library textures are the same in every design and stay.
 */
export interface TextureSource {
  texture(slot: number, png: Uint8Array): THREE.Texture | null;
  clear(): void;
  /** What the decoded image in `slot` holds (alphaKindOf); null until it is decoded. Sources without it report null. */
  alpha?(slot: number): AlphaKind | null;
  /** Library texture `id` (the id shown) once it has arrived; null meanwhile (it is asked for). Sources without it draw library slots gray. */
  library?(id: number): THREE.Texture | null;
  /** What library texture `id` holds (alphaKindOf); null until it has arrived. */
  libraryAlpha?(id: number): AlphaKind | null;
  /** How many library textures asked for haven't arrived. */
  libraryPending?(): number;
  /** Whether the image in `slot` didn't decode: the slot then shows its library texture, as the game's does. */
  failed?(slot: number): boolean;
  /** Whether the image in `slot` was asked for and hasn't landed yet: the slot shows its library texture meanwhile. Sources without it decode at once. */
  decoding?(slot: number): boolean;
  /** How many palette images asked for are still decoding. */
  pending?(): number;
  /** Part `part`'s own picture `key` (icon parts in `iconParts`) once it has arrived; null meanwhile, or for a Sketch that couldn't be read. */
  own?(key: string, part: number, set: PictureSet): THREE.Texture | null;
  /** Whether `key` is a Sketch whose image couldn't be read: its faces show their palette slots. */
  ownFailed?(key: string): boolean;
  /** What own picture `key` holds (alphaKindOf); null until it has arrived. */
  ownAlpha?(key: string): AlphaKind | null;
  /** How many own pictures asked for haven't arrived. */
  ownPending?(): number;
  /** A design is drawn afresh (OwnTextures.startLoad). */
  ownLoad?(): void;
  /** A step reached the view (OwnTextures.stepped). */
  ownStep?(): void;
  /** Forgets the Sketch failures, so their files are read again when asked for; the keys forgotten (OwnTextures.retry). */
  ownRetry?(): ReadonlySet<string>;
}

/**
 * Texels with alpha at or below this are discarded (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:75-76). Mirrors core's DISCARD_ALPHA
 * (packages/core-rs/rust/src/render/lighting.rs), which the api doesn't export.
 */
export const DISCARD_ALPHA = 0.01;

/**
 * What a palette image's alpha channel holds: 'clear' (every texel discarded: an invisible hull), 'blend'
 * (some texel between the discard level and 1, which counts only where the face is blended, blendsOf), 'opaque' (the rest: solid, or cut out
 * texel by texel by the discard alone).
 */
export type AlphaKind = 'clear' | 'blend' | 'opaque';

/**
 * Whether the game blends a face: by its opacity alone (AuScFaceTri::RenderTriangles, OpenShoresMain@063e763 src/lib/math/auscface.cpp:2709-2720), and a decal always
 * (src/lib/atom/entities/vehicles/dasc.cpp:18178-18190). Any other is drawn with blending off, so a half-clear texel is solid there. A decal of a wholly opaque picture needs none.
 */
export function blendsOf(opacity: number, decal: boolean, alpha: AlphaKind | null): boolean {
  return opacity < 1 || (decal && alpha === 'blend');
}

/** The AlphaKind of RGBA bytes (4 per pixel; the alpha is every 4th byte, from the 4th). */
export function alphaKindOf(rgba: ArrayLike<number>): AlphaKind {
  let shown = false;
  for (let i = 3; i < rgba.length; i += 4) {
    const a = rgba[i]! / 255;
    if (a <= DISCARD_ALPHA) continue;
    if (a < 1) return 'blend';
    shown = true;
  }
  return shown || rgba.length < 4 ? 'opaque' : 'clear';
}

/** The problem markers: red, drawn after the handles' order so nothing hides them, 9 px from the centre to each tip. */
const MARKER_COLOUR = VIEW_COLOURS.marker;
const MARKER_ORDER = 6;
const MARKER_PX = 9;

/** A cross of three bars along X, Y and Z, each 2 long (tip to tip) and 0.22 thick, about the origin. */
function crossGeometry(): THREE.BufferGeometry {
  const t = 0.22;
  const bars = [new THREE.BoxGeometry(2, t, t), new THREE.BoxGeometry(t, 2, t), new THREE.BoxGeometry(t, t, 2)];
  const pos: number[] = [];
  for (const b of bars) {
    const g = b.toNonIndexed();
    pos.push(...(g.getAttribute('position').array as Float32Array));
    g.dispose();
    b.dispose();
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  return g;
}

/**
 * Where the view's surface effect frames come from (view/effect-clock.ts wires the ticker and the frames): the frame
 * texture effect number `effect` shows now, null for none (Off, or not arrived), and how many frames are on their way.
 */
export interface EffectSource {
  texture(effect: number): THREE.Texture | null;
  /** Whether the light falls on what that effect shows now, as on damage. Sources without it have none that it does. */
  lit?(effect: number): boolean;
  pending(): number;
}

/**
 * A part of the game's side as the scene draws it, in place of the nothing the game draws of it. `thin`: a line rather than
 * a body, drawn over the ship, so a click takes it before what it shows through. The geometry has one group, of material 0;
 * the scene frees it. The material is the drawer's to free.
 */
export interface GameDrawing {
  readonly geometry: THREE.BufferGeometry;
  readonly material: THREE.Material;
  readonly maps: DrawnMaps;
  readonly thin: boolean;
}
/** Who draws the game's side while it shows (view/game-parts.ts). The scene asks it for no other parts, and builds none while there is no drawer. */
export interface GameDrawer {
  /** The parts to draw now, by id. */
  wants(d: api.Design): ReadonlySet<number>;
  draw(d: api.Design, id: number): GameDrawing | null;
  /** Part `id`'s mesh was placed, shown or hidden, or is gone (null): what is drawn beside it goes along. */
  follow(id: number, mesh: THREE.Mesh | null): void;
}

/** A face whose slot shows nothing yet (its library texture is on its way) or has no palette entry; its paint is mixed over this. */
const GREY = VIEW_COLOURS.part;

/** The ship of one design as the look "As in game" draws it (view/game-look.ts), by core's answer. */
export interface ShipDrawing {
  /** The parts a finished ship shows. */
  readonly seen: ReadonlySet<number>;
  /** Those of them that questions.lookPart draws, as drawPart has them as the designer draws them. */
  readonly other: ReadonlySet<number>;
  /** The key of each picture of a part's own that a ship shows: `ship:` and on, the worker's to make, or `live:` and on (live). */
  readonly pictures: ReadonlyMap<number, string>;
  light(part: number): RoomLight;
  /** The picture of a `live:` key: a screen with somebody aboard. Null until it is there. */
  live(key: string): THREE.Texture | null;
}
/** Who says how a design looks as a ship while that look is on. */
export interface ShipLooker {
  /** The same answer for the same design until it asks for another drawing (ShipScene.shipChanged); null where core can't say, and the view stays solid. */
  of(d: api.Design): ShipDrawing | null;
  /** Parts were shown, hidden, moved or dressed anew: what is drawn beside them goes along. */
  follow(): void;
}

/** What is round the running ship: the color behind everything, and the ground. */
export interface Surroundings {
  readonly sky: THREE.Color;
  readonly group: THREE.Object3D;
  /** Called right before each picture of the running ship, with what draws it: for what has to be drawn elsewhere first. It leaves the renderer as it was. */
  before(renderer: THREE.WebGLRenderer, camera: THREE.Camera): void;
  /** Asks for every program its pictures need, `world` being the scene it hangs in; the answers come when they can be drawn with. */
  programs(renderer: THREE.WebGLRenderer, camera: THREE.Camera, world: THREE.Scene): readonly Promise<unknown>[];
}

/** What the scene draws in place of the editor's picture while Preview runs the ship (beginRun). */
interface Run {
  /** The parts the running ship doesn't have, or never draws. */
  readonly dropped: ReadonlySet<number>;
  /** The parts drawn in another state than the design's: a mesh, or null for nothing there. */
  readonly standing: Map<number, THREE.Mesh | null>;
  /** Every state drawn so far, by part and state, kept so that a door that goes again builds nothing. */
  readonly made: Map<string, THREE.Mesh>;
  /** Where the lift cars stand. */
  readonly places: Map<number, THREE.Matrix4>;
  /** What lights each part; null before the light is there. */
  light: ((part: number) => RoomLight) | null;
  /** Edit mode's hidden faces, to hide again. */
  readonly hiddenFaces: ReadonlyMap<number, ReadonlySet<number>>;
}

export class ShipScene {
  /** The ship. */
  readonly root = new THREE.Group();
  /** Drawn over the ship: the drag handles, and the problem markers (setMarkers). */
  readonly overlays = new THREE.Group();
  /** The problem markers: one cross per point, sized each draw by sizeMarkers. */
  private readonly markers = new THREE.Group();
  private readonly markerGeometry = crossGeometry();
  private readonly markerMaterial = new THREE.MeshBasicMaterial({ color: MARKER_COLOUR, depthTest: false, depthWrite: false, transparent: true });
  private readonly occludeFrontMat = new THREE.MeshBasicMaterial({ colorWrite: false, depthWrite: true, depthTest: true, depthFunc: THREE.AlwaysDepth, side: THREE.FrontSide });
  private readonly occludeDoubleMat = new THREE.MeshBasicMaterial({ colorWrite: false, depthWrite: true, depthTest: true, depthFunc: THREE.AlwaysDepth, side: THREE.DoubleSide });
  private readonly occludeScene = new THREE.Scene();
  private readonly occludeFrustum = new THREE.Frustum();
  private readonly occludeProjScreen = new THREE.Matrix4();

  private design: api.Design | null = null;
  /** What each palette slot of `design` shows (api.slotSources), worked out at each load. */
  private sources: readonly api.SlotSource[] = [];
  private readonly meshes = new Map<number, THREE.Mesh>();
  private readonly materials = new Map<string, PaintedMaterial>();
  private readonly materialLooks = new Map<string, FaceLook>();
  private readonly looksOf = new Map<number, FaceLook[]>();
  /** Each drawn part's count of shown faces painted in a theme color (themedFaces). */
  private readonly themedOf = new Map<number, number>();
  /** Which pictures icon parts show (setIconParts). */
  private icons: IconParts = 'drydock';
  private readonly mapsOf = new Map<number, DrawnMaps>();
  /** Per part, worked out the first time faceDrawing asks: each face's drawn triangles. */
  private readonly faceTris = new Map<number, number[][]>();
  private readonly preview = new Map<number, THREE.Matrix4>();
  /** The parts under an element preview: their own drawn positions, to put back. */
  private readonly ownPositions = new Map<number, Float32Array>();
  /** The parts whose default tiles keep their size in the drag that runs (setTiles). */
  private readonly tiles = new Map<number, LiveTiles>();
  /** For a part previewed with faces folding: its other drawn attributes as they were before the faces were cut anew. */
  private readonly ownCorners = new Map<number, Map<string, THREE.TypedArray>>();
  private planes: THREE.Plane[] = [];
  /** The parts hideParts hides: a tool preview draws them in their place. */
  private hidden: ReadonlySet<number> = new Set();
  /** The parts setShown leaves out: hidden with the game's flag, or outside local view. */
  private off: ReadonlySet<number> = new Set();
  /** The parts leaveOtherFloors leaves out: the game's side of the floors that aren't shown. */
  private away: ReadonlySet<number> = new Set();
  /** Copies of parts drawn moved while Shift+D or Alt+D runs (setCopyPreview), in the overlays while there are any. */
  private readonly copies = new THREE.Group();
  /** The parts drawn with faces left out (setHiddenFaces): their look groups as drawn whole, to put back. */
  private readonly wholeGroups = new Map<number, { groups: { start: number; count: number; materialIndex: number }[]; faces: ReadonlySet<number> }>();
  /** Each drawn part's look materials, in its groups' order: what solid draws, and what the display modes start from. */
  private readonly lookMaterials = new Map<number, THREE.Material[]>();
  /** The display modes' materials and extras (display-modes.ts). */
  private readonly modes: DisplayModes;
  /** One texture alone, and what is lit (setOnly, setLit). */
  private readonly alone = new OnlyTexture();
  /** Who has each of the two, null while nobody has: another's null leaves it as it is. */
  private onlyFor: GlassOwner | null = null;
  /** The parts whose glass no click takes (setGlass). */
  private passed: ReadonlySet<number> = new Set();
  private litFor: GlassOwner | null = null;
  /** By drawing: which faces of the part its faces are, and each face's first drawn triangle. Worked out when first asked. */
  private readonly faceRunsOf = new WeakMap<DrawnMaps, readonly FaceRun[]>();
  private readonly firstTris = new WeakMap<DrawnMaps, Int32Array>();
  private readonly redrawListeners = new Set<() => void>();
  private readonly displayListeners = new Set<(s: DisplayState) => void>();
  /** What the faces left out are drawn with: nothing. */
  private readonly offMaterial = new THREE.MeshBasicMaterial({ visible: false });
  /** The state previews (setStatePreview), by part and owner: each a group in the overlays holding the state's mesh. */
  private readonly states = new Map<string, THREE.Group>();
  /** Whether part `id` has a state preview of any owner. */
  private hasState(id: number): boolean {
    for (const g of this.states.values()) if (g.userData.part === id) return true;
    return false;
  }
  /** Who draws the game's side (setGameDrawer), null while it is out of sight; and the parts it draws, each with whether it is thin. */
  private game: GameDrawer | null = null;
  private readonly gameDrawn = new Map<number, boolean>();
  /** What the viewport draws round the running ship; none of it outside a run. */
  surroundings: Surroundings | null = null;
  /** The running ship, or null outside Preview. */
  private run: Run | null = null;
  /** The states drawn of the running ship: in the ship's root while it runs, so a ray meets a leaf where it stands. */
  private readonly runGroup = new THREE.Group();
  /** Each look material's copy lit as aboard, made at the first Preview and kept until the looks go, so the next one compiles nothing. */
  private readonly aboardOf = new Map<PaintedMaterial, PaintedMaterial>();
  /** Who says how the ship looks in the game (setLooker), and its answer for the design shown while that look is on; null outside it. */
  private looker: ShipLooker | null = null;
  private ship: ShipDrawing | null = null;
  private conditionNow: ShipCondition = AT_REST;
  /** Each look material's copy lit as on a finished ship, made when that look is first on and kept until the looks go. */
  private readonly shipOf = new Map<PaintedMaterial, PaintedMaterial>();
  /** The look a material was made for, an aboard copy's too. */
  private readonly lookOf = new WeakMap<THREE.Material, FaceLook>();
  /** The surface effects' frames (setEffectSource); none until set, so effect faces draw their own look alone. */
  private effects: EffectSource | null = null;

  /**
   * `o.wires` gives the wireframe's wire edges (setWireSource); onRedraw's listeners are told when a wire arrives after
   * its part was drawn.
   */
  constructor(private readonly textures: TextureSource, o: { wires?: WireSource } = {}) {
    this.modes = new DisplayModes();
    this.modes.setSource(o.wires ?? null);
    this.modes.wearBack = (id, m) => (this.marks && !this.gameDrawn.has(id) ? this.alone.wear(m) : m);
    this.modes.built = (id) => {
      const mesh = this.meshes.get(id);
      if (mesh) this.modes.follow(id, mesh);
      this.showModes();
      this.redrawn();
    };
    this.root.name = 'ship';
    this.overlays.name = 'overlays';
    this.markers.name = 'problem markers';
    this.copies.name = 'copies';
    this.runGroup.name = 'running ship';
  }

  /** Marks `points` with a red cross each, drawn over the ship; an empty list clears them. */
  setMarkers(points: readonly api.Vec3[]): void {
    this.markers.clear();
    // In the overlays only while there are markers, so an empty overlay group means nothing is drawn over the ship.
    if (points.length) this.overlays.add(this.markers);
    else this.markers.removeFromParent();
    for (const q of points) {
      const m = new THREE.Mesh(this.markerGeometry, this.markerMaterial);
      m.renderOrder = MARKER_ORDER;
      m.position.set(q[0], q[1], q[2]);
      this.markers.add(m);
    }
  }

  /** The points marked now. */
  markerPoints(): api.Vec3[] {
    return this.markers.children.map((m) => [m.position.x, m.position.y, m.position.z] as unknown as api.Vec3);
  }

  /** Sizes each marker for `ftPerPx(point)` feet per screen pixel there, so it is the same size on screen at any zoom. */
  sizeMarkers(ftPerPx: (p: api.Vec3) => number): void {
    for (const m of this.markers.children) m.scale.setScalar(MARKER_PX * ftPerPx([m.position.x, m.position.y, m.position.z] as unknown as api.Vec3));
  }

  /** Draws `d` from scratch. Cached textures are dropped: another design may hold other images in the same slots. */
  load(d: api.Design): void {
    this.endRun(); // it was the last design's
    this.clearParts();
    this.clearMaterials();
    this.textures.clear();
    this.textures.ownLoad?.();
    this.design = d;
    // The faces shown alone or lit were the last design's.
    this.alone.setOnly(null);
    this.alone.setLit(null);
    this.onlyFor = this.litFor = null;
    this.showAlone();
    this.away = new Set();
    this.sources = api.slotSources(d);
    // The ids hideParts hid were the last design's: the new one shows every part.
    this.hidden = new Set();
    this.ship = this.shipNow();
    for (const id of questions.drawList(drawing(d))) this.build(d, id);
    this.drawGame();
  }

  /** Who draws the parts of the game's side from now on; null: nobody, and they are drawn as the game does, which for most is not at all. */
  setGameDrawer(g: GameDrawer | null): void {
    if (g === this.game) return;
    // Those drawn by the one before are let go of by it.
    const were = [...this.gameDrawn.keys()];
    if (were.length && this.design) {
      const before = this.game;
      this.game = null;
      for (const id of were) before?.follow(id, null);
      if (this.drawAgain(this.design, were).rebuilt.length) this.inFileOrder(this.design);
    }
    this.game = g;
    this.drawGame();
  }

  /** Draws the game's side as its drawer wants it now: only the parts that come or go are drawn again. */
  drawGame(): void {
    const d = this.design;
    if (!d) return;
    const want = this.game?.wants(d) ?? new Set<number>();
    const other = [...want].filter((id) => !this.gameDrawn.has(id)).concat([...this.gameDrawn.keys()].filter((id) => !want.has(id)));
    if (!other.length) return;
    if (this.drawAgain(d, other).rebuilt.length) this.inFileOrder(d);
    this.redrawn();
  }

  /** Whether part `id` is drawn as one of the game's side: a 'thin' line, or a 'body'; null for any other. */
  gameSide(id: number): 'thin' | 'body' | null {
    const thin = this.gameDrawn.get(id);
    return thin === undefined ? null : thin ? 'thin' : 'body';
  }

  /**
   * Brings the drawing up to `d`, which differs from the design drawn by what `record` says (null: that isn't known, so all
   * of it is drawn afresh). The parts whose drawing is another are drawn again, those left alone keep their shapes. The
   * images are dropped only when an image differs, and the materials made again only then or when a slot shows something
   * else (slotSources: a library texture, the hull's plate). Returns the ids now drawn afresh and the ids no longer drawn.
   */
  applyChange(d: api.Design, record: ChangeRecord | null): { rebuilt: number[]; removed: number[] } {
    const was = this.design;
    if (!was || !record) {
      const before = this.ids();
      this.load(d);
      const after = new Set(this.ids());
      return { rebuilt: [...after], removed: before.filter((id) => !after.has(id)) };
    }
    this.design = d;
    // A step reached the view: own pictures answered stale since are asked for again, however many steps came in a row.
    this.textures.ownStep?.();
    // A step of the companion's alone draws nothing else.
    if (was === d) {
      this.refreshOwn();
      return { rebuilt: [], removed: [] };
    }
    const lookedAs = this.ship;
    this.ship = this.shipNow();
    let repaint = false;
    // The hull's plate goes by its material, which is in the properties.
    if (record.head.images || record.head.properties) {
      const sources = api.slotSources(d);
      const images = record.head.images && !sameImages(was, d);
      repaint = images || JSON.stringify(sources) !== JSON.stringify(this.sources);
      this.sources = sources;
      if (images) this.textures.clear();
    }
    if (repaint) {
      // A state preview wears the old materials, as copies do: both go, as at a load.
      for (const g of [...this.states.values()]) this.dropState(g.userData.part as number);
      this.clearMaterials();
    }
    const gone: number[] = [];
    for (const id of record.removed) if (this.drop(id)) gone.push(id);
    const drawn = this.drawAgain(d, new Set([...record.added, ...redrawn(record), ...lookedOther(lookedAs, this.ship)]));
    if (this.ship && this.ship !== lookedAs) this.lightShip();
    if (repaint) {
      const fresh = new Set(drawn.rebuilt);
      for (const [id, looks] of this.looksOf) {
        if (fresh.has(id)) continue;
        this.lookMaterials.set(id, looks.map((l) => this.material(l)));
        this.dress(id);
      }
      this.showDrawn();
    }
    // An own picture whose answer came back stale (the design had moved on) is asked for again now.
    this.refreshOwn();
    if (record.head.name || record.head.images) this.retryOwn();
    this.modes.askAgain();
    const removed = [...gone, ...drawn.removed];
    // Copies being placed (Shift+D) share the old shapes and materials.
    if (repaint || drawn.rebuilt.length || removed.length) this.setCopyPreview([], null);
    if (drawn.rebuilt.length) this.inFileOrder(d);
    return { rebuilt: drawn.rebuilt, removed };
  }

  // ------------------------------------------------------------ the look "As in game" (view/game-look.ts)

  /** Who says how the ship looks in the game; asked while the view's shading is 'game'. */
  setLooker(l: ShipLooker | null): void {
    this.looker = l;
    this.shipChanged();
  }

  /** Whether the ship is drawn as the game draws it: that look is on and core could say how. */
  get asInGame(): boolean {
    return this.ship !== null && this.run === null;
  }

  /** What happens to the ship while that look is on. */
  get condition(): ShipCondition {
    return this.conditionNow;
  }

  /** Puts the ship in condition `c` until it is called again, kept across designs; setDisplay's listeners hear of it. */
  setCondition(c: ShipCondition): void {
    this.conditionNow = c;
    this.shipChanged();
    for (const fn of [...this.displayListeners]) fn(this.display);
    this.redrawn();
  }

  /** The looker has another answer for the design shown, or the look was turned on or off: only what differs is drawn again. */
  shipChanged(): void {
    // Preview draws the ship in a light of its own; its end asks again.
    if (this.run) return;
    const was = this.ship;
    this.ship = this.shipNow();
    if (was === this.ship || !this.design) return;
    const ids = [...lookedOther(was, this.ship)].filter((id) => api.getPart(this.design!, id) !== null);
    if (ids.length && this.drawAgain(this.design, ids).rebuilt.length) this.inFileOrder(this.design);
    // On or off: every part has other materials. Else the lights alone are others.
    if (!was || !this.ship) this.dressAll();
    else this.lightShip();
    this.refreshEffects();
    this.redrawn();
  }

  /** The lights of the ship are given out anew (the eye went into a room or out of it), and what shows of it follows. */
  lightShip(): void {
    if (!this.ship) return;
    if (!this.run) for (const [id, mesh] of this.meshes) takeLight(mesh.geometry, this.ship.light(id));
    for (const g of this.states.values()) this.dressState(g.userData.part as number, g);
    this.showDrawn();
  }

  private shipNow(): ShipDrawing | null {
    return this.display.shading === 'game' && this.design ? (this.looker?.of(this.design) ?? null) : null;
  }

  /** Where part `id` is drawn while something moves it (setPreview); null where it stands. */
  movedTo(id: number): THREE.Matrix4 | null {
    return this.preview.get(id) ?? null;
  }

  /** Whether part `id`, which itself may draw nothing, is hidden with the game's flag, outside local view, of another floor, or behind a preview. */
  setAside(id: number): boolean {
    return this.off.has(id) || this.away.has(id) || this.hidden.has(id);
  }

  /** `looks` as the ship's own light falls on them. */
  private litLooks(looks: readonly THREE.Material[]): readonly THREE.Material[] {
    return this.ship ? looks.map((m) => (m instanceof PaintedMaterial ? this.onShip(m) : m)) : looks;
  }

  private onShip(m: PaintedMaterial): PaintedMaterial {
    let c = this.shipOf.get(m);
    if (c) return c;
    c = m.clone();
    c.onShip = true;
    c.clippingPlanes = this.planes;
    this.shipOf.set(m, c);
    const look = this.lookOf.get(m);
    if (look) this.lookOf.set(c, look);
    return c;
  }

  /** Draws parts `ids` again as `d` has them; the ids drawn, and those that were and no longer are. */
  private drawAgain(d: api.Design, ids: Iterable<number>): { rebuilt: number[]; removed: number[] } {
    const rebuilt: number[] = [];
    const removed: number[] = [];
    for (const id of ids) {
      // A part drawn again keeps its wireframe wire until the new one is built (DisplayModes.dress).
      const had = this.drop(id, true);
      if (this.build(d, id)) rebuilt.push(id);
      else {
        this.modes.drop(id);
        this.showModes();
        if (had) removed.push(id);
      }
    }
    return { rebuilt, removed };
  }

  /** The meshes in the design's part order, as a load adds them: a ray's ties and ids() go by it. */
  private inFileOrder(d: api.Design): void {
    const at = new Map(Array.from(questions.partTable(drawing(d)).id, (id, i) => [id, i]));
    this.root.children.sort((a, b) => at.get(a.userData.partId as number)! - at.get(b.userData.partId as number)!);
    const meshes = [...this.meshes].sort(([a], [b]) => at.get(a)! - at.get(b)!);
    this.meshes.clear();
    for (const [id, mesh] of meshes) this.meshes.set(id, mesh);
  }

  /** The drawn mesh of part `id` (userData.partId is the id), or null. */
  object(id: number): THREE.Object3D | null {
    return this.meshes.get(id) ?? null;
  }

  /**
   * How face `face` of part `part` is drawn: the part's mesh, the face's look material and its drawn triangles' indices
   * in the part's buffer (from DrawnMaps.drawnToFace). `face` indexes api.designerFaces(design, part).faces, the list the
   * game's designer draws and core's faceColours numbers: the list drawn here is the same one, face for face
   * (shared/view-faces.ts). Null when the part isn't drawn, or the face isn't (it has no drawable triangle). For the
   * parity check.
   */
  faceDrawing(part: number, face: number): { mesh: THREE.Mesh; material: PaintedMaterial; tris: readonly number[] } | null {
    const mesh = this.meshes.get(part);
    const maps = this.mapsOf.get(part);
    const looks = this.lookMaterials.get(part);
    if (!mesh || !maps || !looks) return null;
    let of = this.faceTris.get(part);
    if (!of) {
      const list = Array.from(maps.triCounts, (): number[] => []);
      maps.drawnToFace.forEach((f, t) => void list[f]!.push(t));
      this.faceTris.set(part, (of = list));
    }
    const tris = of[face];
    if (!tris?.length) return null;
    // The look groups as drawn whole: setHiddenFaces splits them, and its off material is no look.
    const groups = this.wholeGroups.get(part)?.groups ?? mesh.geometry.groups;
    const v = 3 * tris[0]!;
    const g = groups.find((x) => v >= x.start && v < x.start + x.count);
    const material = g ? looks[g.materialIndex ?? 0] : undefined;
    return material instanceof PaintedMaterial ? { mesh, material, tris } : null;
  }

  /** Every look material the drawn parts use now, for the parity check's live-program check. */
  lookMaterialList(): PaintedMaterial[] {
    return this.ship ? [...this.shipOf.values()] : [...this.materials.values()];
  }

  /** The look materials of the parts drawn now. One worn only by parts out of sight waits with its program till they are drawn again. */
  wornInSight(): Set<THREE.Material> {
    return new Set([...this.meshes].flatMap(([id, mesh]) => (mesh.visible ? this.litLooks(this.lookMaterials.get(id) ?? []) : [])));
  }

  /** How many textures the view still waits for: library textures, effect frames and own pictures not arrived, palette images not decoded. */
  texturesPending(): number {
    return (this.textures.libraryPending?.() ?? 0) + (this.textures.pending?.() ?? 0) + (this.textures.ownPending?.() ?? 0) + (this.effects?.pending() ?? 0);
  }

  /**
   * How many faces of the parts shown are painted in a theme color (the designer shows them in its own colors): those
   * setShown leaves out (hidden, or outside local view) aren't counted.
   */
  themedFaces(): number {
    let n = 0;
    for (const [id, c] of this.themedOf) if (!this.off.has(id)) n += c;
    return n;
  }

  /** Where effect frames come from from now on (null: none); every effect face takes its frame now. */
  setEffectSource(src: EffectSource | null): void {
    this.effects = src;
    this.refreshEffects();
  }

  /**
   * Each effect material takes the frame its effect shows now (the source's), swapping its texture uniform: no new
   * material, no new program. True when any frame changed, so the caller knows to draw.
   */
  refreshEffects(): boolean {
    let changed = false;
    for (const [key, mat] of this.materials) {
      const e = this.materialLooks.get(key)!.effect;
      if (!e) continue;
      const t = this.effects?.texture(e) ?? null;
      const lit = t !== null && this.effects?.lit?.(e) === true;
      if (t === mat.effectMap && lit === mat.effectLit) continue;
      mat.effectMap = t;
      mat.effectLit = lit;
      changed = true;
    }
    return changed;
  }

  /** The drawn, visible meshes with a face showing a surface effect frame: what the effect ticker looks for in sight. */
  effectMeshes(): THREE.Mesh[] {
    const out: THREE.Mesh[] = [];
    for (const [id, mesh] of this.meshes) if (mesh.visible && this.looksOf.get(id)?.some((l) => l.effect)) out.push(mesh);
    return out;
  }

  /** A library texture as this view has it, and what its alpha asks of the draw, for what Preview draws beside the running ship: both show the one texture. Null until it is here; it is asked for by asking. */
  libraryTexture(id: number): { readonly map: THREE.Texture; readonly alpha: AlphaKind | null } | null {
    const map = this.textures.library?.(id) ?? null;
    return map && { map, alpha: this.textures.libraryAlpha?.(id) ?? null };
  }
  /** The frame effect `effect` shows now, for the same. */
  effectFrame(effect: number): THREE.Texture | null {
    return this.effects?.texture(effect) ?? null;
  }

  /** Which pictures icon parts show now. */
  get iconParts(): IconParts {
    return this.icons;
  }

  /**
   * Shows icon parts with Drydock's icons ('drydock') or the game designer's pictures ('game') until called again, kept
   * across designs. Icon parts drawn now take the other set's pictures in place: their faces and buffers stay, only
   * their own looks' keys change; other parts keep theirs.
   */
  setIconParts(x: IconParts): void {
    if (x === this.icons) return;
    this.icons = x;
    const d = this.design;
    if (!d) return;
    for (const [id, looks] of this.looksOf) {
      if (!api.ICON_PART_TYPES.includes(api.getPart(d, id)?.type ?? -1)) continue;
      const pic = api.ownPicture(d, id, { iconParts: x });
      // New looks: the old ones stay with the materials made for them.
      const next = looks.map((l) => (l.own ? { ...l, own: pic ? { key: pic.key, part: id } : null } : l));
      this.looksOf.set(id, next);
      this.lookMaterials.set(id, next.map((l) => this.material(l)));
      this.dress(id);
    }
    if (this.byAlpha) this.refreshAlpha();
    this.redrawn();
  }

  /** Part `id`'s drawn maps (the same object until the part is drawn again), or null when it isn't drawn. */
  drawnMaps(id: number): DrawnMaps | null {
    return this.mapsOf.get(id) ?? null;
  }

  /** The corners' places, by triangle, of the stored face part `id` drew as drawn triangle `triangle` (a raycast's faceIndex); null for none. */
  drawnFaceAt(id: number, triangle: number): FacePlaces | null {
    const at = this.mapsOf.get(id)?.drawnToFace[triangle];
    if (at === undefined || !this.design) return null;
    const face = questions.drawnFaces(drawing(this.design), id, [at])[0];
    if (!face) return null;
    const c = questions.corners(drawing(this.design), id, [face.face]);
    const corner = (i: number): { pos: api.Vec3 } => ({ pos: [c[i * 3]!, c[i * 3 + 1]!, c[i * 3 + 2]!] });
    return { tris: Array.from({ length: c.length / 9 }, (_, t) => [corner(t * 3), corner(t * 3 + 1), corner(t * 3 + 2)]) };
  }

  ids(): number[] {
    return [...this.meshes.keys()];
  }

  /** The world box of parts `ids` (every drawn part when left out); null when none of them is drawn. */
  boxOf(ids?: readonly number[]): Box | null {
    const box = new THREE.Box3();
    this.root.updateMatrixWorld(true);
    for (const id of ids ?? this.ids()) {
      const m = this.meshes.get(id);
      if (m) box.expandByObject(m);
    }
    return box.isEmpty() ? null : { min: box.min.toArray() as unknown as api.Vec3, max: box.max.toArray() as unknown as api.Vec3 };
  }

  /**
   * The box of each of parts `ids` as a pick has it, by id: a part nothing draws, or that shows only as one of the game's,
   * by its own place in the design. So a pick has the same middle whether or not View › Show Game Parts is on.
   */
  boxesOf(ids: Iterable<number>): Map<number, Box> {
    const out = new Map<number, Box>();
    this.root.updateMatrixWorld(true);
    const box = new THREE.Box3();
    for (const id of ids) {
      const m = this.drawsItself(id) ? this.meshes.get(id)! : null;
      if (m) box.makeEmpty().expandByObject(m);
      else {
        const own = this.design && ownBox(this.design, id);
        if (!own) continue;
        box.min.fromArray(own.min as unknown as number[]);
        box.max.fromArray(own.max as unknown as number[]);
        const moved = this.preview.get(id);
        if (moved) box.applyMatrix4(moved);
      }
      if (!box.isEmpty()) out.set(id, { min: box.min.toArray() as unknown as api.Vec3, max: box.max.toArray() as unknown as api.Vec3 });
    }
    return out;
  }

  /** The box of the picked parts `ids` together, those out of sight with the rest (boxesOf); null when none has a place. */
  pickBox(ids: readonly number[]): Box | null {
    const box = new THREE.Box3();
    for (const b of this.boxesOf(ids).values()) box.expandByPoint(new THREE.Vector3(...b.min)).expandByPoint(new THREE.Vector3(...b.max));
    return box.isEmpty() ? null : { min: box.min.toArray() as unknown as api.Vec3, max: box.max.toArray() as unknown as api.Vec3 };
  }

  /** Whether part `id` is drawn as the game draws it, not left undrawn or shown as one of the game's side. */
  drawsItself(id: number): boolean {
    return this.meshes.has(id) && !this.gameDrawn.has(id);
  }

  /** Whether the view shows part `id`: it is drawn, and not left out by setShown or leaveOtherFloors. A preview in its place counts as itself. */
  inSight(id: number): boolean {
    return this.meshes.has(id) && !this.off.has(id) && !this.away.has(id) && !this.unseen(id);
  }

  /**
   * The box to frame the view on: the Hull and Room parts'; every part's when there are none. A Room part under a foot across is
   * there for a room's light alone, and says nothing about where the ship is. `shownOnly` (Frame All)
   * leaves out the parts setShown leaves out; the bow marker takes every part, so hiding one doesn't move it.
   */
  frameBox(shownOnly = false): Box | null {
    const d = this.design;
    if (!d) return null;
    const shown = shownOnly ? this.ids().filter((id) => !this.off.has(id)) : this.ids();
    const frame = shown.filter((id) => {
      const name = api.partTypeName(api.getPart(d, id)!.type);
      if (name !== 'Room') return name === 'Hull';
      const b = this.boxOf([id]);
      return b !== null && b.max.some((x, i) => x - b.min[i]! >= 1);
    });
    return this.boxOf(frame.length ? frame : shown);
  }

  /**
   * The faces whose tiles keep their size while setPreview or setElementPreview stretches them (core's tiledFaces): told before the
   * first of them. Putting a part back forgets its own.
   */
  setTiles(of: readonly { readonly part: number; readonly faces: readonly number[] }[]): void {
    for (const { part, faces } of of) {
      const g = this.meshes.get(part)?.geometry;
      const maps = this.mapsOf.get(part);
      if (!g || !maps || this.tiles.has(part)) continue;
      const [position, uv] = [g.getAttribute('position'), g.getAttribute('uv')] as THREE.BufferAttribute[];
      if (position && uv) this.tiles.set(part, new LiveTiles(position.array as Float32Array, uv.array as Float32Array, maps.drawnToFace, new Set(faces)));
    }
  }

  /** Lays part `id`'s tiles for how it is drawn now, by `lay`; null puts its own back. */
  private layTiles(id: number, lay: ((t: LiveTiles, out: Float32Array) => void) | null): void {
    const t = this.tiles.get(id);
    const uv = t && (this.meshes.get(id)?.geometry.getAttribute('uv') as THREE.BufferAttribute | undefined);
    if (!t || !uv) return;
    if (lay) lay(t, uv.array as Float32Array);
    else {
      t.reset(uv.array as Float32Array);
      this.tiles.delete(id);
    }
    uv.needsUpdate = true;
  }

  /** Draws parts `ids` moved by `m` (row-major; a function gives each part its own) until it is called again for them with null. */
  setPreview(ids: readonly number[], m: api.Mat4 | ((id: number) => api.Mat4) | null): void {
    const toThree = (x: api.Mat4): THREE.Matrix4 => new THREE.Matrix4().set(...(x as unknown as Parameters<THREE.Matrix4['set']>));
    const one = m && typeof m !== 'function' ? toThree(m) : null;
    for (const id of ids) {
      if (typeof m === 'function') this.preview.set(id, toThree(m(id)));
      else if (one) this.preview.set(id, one.clone());
      else this.preview.delete(id);
      const mesh = this.meshes.get(id);
      if (mesh) this.place(mesh, id);
      if (this.tiles.has(id)) this.layTiles(id, m && ((t, out) => t.scaled(typeof m === 'function' ? m(id) : m, out)));
    }
    this.followLines();
    if (this.ship) this.looker?.follow();
  }

  /**
   * Draws a copy of each of parts `ids` moved by `m` (row-major), the parts themselves left where they are, as Shift+D
   * and Alt+D show the copies before they are put down; null takes the copies away. Each call replaces the last. The
   * copies share the parts' geometry and materials, and sit in the overlays, so picking and the offscreen passes never
   * meet them.
   */
  setCopyPreview(ids: readonly number[], m: api.Mat4 | null): void {
    this.copies.clear();
    this.overlays.remove(this.copies);
    if (!m) return;
    const mat = new THREE.Matrix4().set(...(m as unknown as Parameters<THREE.Matrix4['set']>));
    for (const id of ids) {
      const mesh = this.meshes.get(id);
      if (!mesh || !this.inSight(id)) continue; // a copy of one out of sight stays out of sight too
      const copy = mesh.clone();
      copy.matrixAutoUpdate = false;
      copy.matrix.copy(mat);
      copy.matrixWorldNeedsUpdate = true;
      copy.visible = true;
      // The display mode's wire and back faces go with the copy (a wireframe copy is its wire alone).
      for (const extra of this.modes.drawnFor(id)) {
        const e = extra.clone();
        e.name = `${extra.name} (copy)`;
        e.matrix.identity();
        e.visible = true;
        copy.add(e);
      }
      this.copies.add(copy);
    }
    if (this.copies.children.length) this.overlays.add(this.copies);
  }

  /** How many part copies setCopyPreview draws now. */
  get copyCount(): number {
    return this.copies.children.length;
  }

  /**
   * Draws each folded face's triangles over the drawn vertices it has: a fold adds no point, so it has as many
   * triangles as before. Each new corner takes what a vertex of the face at that point carries.
   */
  private cut(part: number, geometry: THREE.BufferGeometry, maps: DrawnMaps, positions: Float32Array, cuts: readonly FoldCut[]): void {
    const cutOf = new Map(cuts.flatMap((c, i) => c.stored.map((f) => [f, i] as const)));
    const drawn: number[][] = cuts.map(() => []);
    maps.drawnToFace.forEach((f, k) => {
      const i = cutOf.get(f);
      if (i !== undefined) drawn[i]!.push(k);
    });
    const others = Object.entries(geometry.attributes).filter(([name]) => name !== 'position') as [string, THREE.BufferAttribute][];
    const own = new Map(others.map(([name, at]) => [name, at.array.slice()]));
    this.ownCorners.set(part, own);
    const position = (geometry.getAttribute('position') as THREE.BufferAttribute).array as Float32Array;
    const toPoint = maps.drawnToPoint;
    cuts.forEach((c, i) => {
      const at = drawn[i]!;
      if (at.length !== c.triangles.length) return;
      const from = new Map(at.flatMap((k) => [3 * k, 3 * k + 1, 3 * k + 2].map((v) => [toPoint[v]!, v] as const)));
      c.triangles.forEach(([x, y, z], j) => {
        // Drawn as (a, c, b), as every stored triangle is.
        [x, z, y].forEach((p, corner) => {
          const to = 3 * at[j]! + corner;
          position.set(positions.subarray(3 * p, 3 * p + 3), 3 * to);
          const v = from.get(p);
          if (v === undefined) return;
          for (const [name, attribute] of others) {
            const n = attribute.itemSize;
            attribute.array.set(own.get(name)!.subarray(n * v, n * v + n), n * to);
          }
        });
      });
    });
    for (const [, attribute] of others) attribute.needsUpdate = true;
  }

  /** The other attributes of a part as they were before `cut`. */
  private uncut(part: number, geometry: THREE.BufferGeometry): void {
    const own = this.ownCorners.get(part);
    if (!own) return;
    this.ownCorners.delete(part);
    for (const [name, array] of own) {
      const attribute = geometry.getAttribute(name) as THREE.BufferAttribute;
      attribute.array.set(array);
      attribute.needsUpdate = true;
    }
  }

  /**
   * Draws part `part`'s points at `positions` (edit mode's preview of G, R or S: 3 numbers a welded point, as
   * ElementPreview gives them): each drawn vertex v takes positions[3 * drawnToPoint[v]]. The normals and UVs stay until
   * the edit's own step redraws the part; the triangles of the faces in `cuts` (those the drag folds) are drawn as they
   * will be cut. Null puts the part's own drawing back. A part not drawn is left alone.
   */
  setElementPreview(part: number, positions: Float32Array | null, cuts: readonly FoldCut[] = []): void {
    const mesh = this.meshes.get(part);
    const maps = this.mapsOf.get(part);
    if (!mesh || !maps) return;
    const attr = mesh.geometry.getAttribute('position') as THREE.BufferAttribute;
    const a = attr.array as Float32Array;
    this.uncut(part, mesh.geometry);
    if (positions === null) {
      const own = this.ownPositions.get(part);
      if (!own) return;
      a.set(own);
      this.ownPositions.delete(part);
      this.layTiles(part, null);
    } else {
      if (!this.ownPositions.has(part)) this.ownPositions.set(part, a.slice());
      const toPoint = maps.drawnToPoint;
      for (let v = 0; v < toPoint.length; v++) {
        const p = 3 * toPoint[v]!;
        a[3 * v] = positions[p]!;
        a[3 * v + 1] = positions[p + 1]!;
        a[3 * v + 2] = positions[p + 2]!;
      }
      this.layTiles(part, (t, out) => t.moved(a, out));
      if (cuts.length) this.cut(part, mesh.geometry, maps, positions, cuts);
    }
    attr.needsUpdate = true;
    mesh.geometry.computeBoundingBox();
    mesh.geometry.computeBoundingSphere();
    this.followLines();
  }

  /**
   * Hides parts `ids` (a tool preview shows them as they would be after it) until it is called with null; a part drawn
   * again meanwhile stays hidden. Each call replaces the last.
   */
  hideParts(ids: readonly number[] | null): void {
    this.hidden = new Set(ids ?? []);
    this.showDrawn();
  }
  /** Whether part `id` is out of sight only because a preview is drawn in its place. The design still has it there. */
  behindPreview(id: number): boolean {
    return this.hidden.has(id) && !this.off.has(id) && !this.away.has(id);
  }

  /**
   * Leaves parts `off` out of the drawing (hidden with the game's flag, or outside local view) until it is called again:
   * neither drawn, nor met by a click, a box or the depth pass, as none of those meets a mesh that isn't visible. Kept
   * apart from hideParts, a tool preview's, and combined with it; a part drawn again meanwhile stays out.
   */
  setShown(off: ReadonlySet<number>): void {
    this.off = new Set(off);
    this.showDrawn();
  }

  /**
   * Leaves parts `ids` out too, apart from setShown's: the walked spaces, paths and barriers of the rooms on other floors
   * while one floor is shown, as their lines would show through its floor. An empty set brings them back.
   */
  leaveOtherFloors(ids: ReadonlySet<number>): void {
    if (ids.size === this.away.size && [...ids].every((id) => this.away.has(id))) return;
    this.away = new Set(ids);
    this.showDrawn();
  }

  /**
   * Leaves faces `faces` (stored face indices) of part `id` out of its drawing, or draws it whole again with null or
   * none: edit mode's hidden faces, as Blender's edit mode draws them, while object mode draws every face. Their
   * triangles take a material of their own that draws nothing and that seesThrough calls clear, so the depth and id
   * passes leave them out too. A part drawn again (any step on it) is drawn whole until this is called again. The same
   * set again changes nothing.
   */
  setHiddenFaces(id: number, faces: ReadonlySet<number> | null): void {
    const mesh = this.meshes.get(id);
    const maps = this.mapsOf.get(id);
    const looks = this.lookMaterials.get(id);
    if (!mesh || !maps || !looks) return;
    const g = mesh.geometry;
    let whole = this.wholeGroups.get(id);
    if (!faces?.size) {
      if (!whole) return;
      g.clearGroups();
      for (const x of whole.groups) g.addGroup(x.start, x.count, x.materialIndex);
      this.wholeGroups.delete(id);
      this.dress(id);
      return;
    }
    if (whole?.faces === faces) return;
    if (!whole) whole = { groups: g.groups.map((x) => ({ start: x.start, count: x.count, materialIndex: x.materialIndex ?? 0 })), faces };
    this.wholeGroups.set(id, { ...whole, faces });
    const off = looks.length;
    g.clearGroups();
    // Each look's run of triangles, split where they pass from drawn faces to faces left out and back.
    for (const x of whole.groups) {
      let from = x.start;
      let out: boolean | null = null;
      for (let v = x.start; v < x.start + x.count; v += 3) {
        const o = faces.has(maps.drawnToFace[v / 3]!);
        if (out !== null && o !== out) {
          g.addGroup(from, v - from, out ? off : x.materialIndex);
          from = v;
        }
        out = o;
      }
      if (out !== null) g.addGroup(from, x.start + x.count - from, out ? off : x.materialIndex);
    }
    this.dress(id);
  }

  /**
   * Draws `drawing` (a door's stored state: drawPart with that state) in part `id`'s place, the part's own mesh hidden
   * meanwhile: the door builder's state preview. It sits in the overlays with the look materials the ship's faces use,
   * dressed for the display mode as the part is (and again at each setDisplay), so a cut or a clipping box clips it as
   * it clips the ship, and picking and the offscreen passes never meet it. The door's collision box is the door marks'
   * (view/door-marks.ts), shown with or without a preview, so the preview draws none. A drawing with no triangle (a state
   * stored empty) draws nothing, as the game draws nothing. Null puts the part back. A rebuild of the part, or another
   * design, drops it. A preview is kept by its part and its `owner` (the door preview's 'door' by default, the
   * projection gizmo's own): another owner's preview of the same part stays when this one is set or put away.
   *
   * A drawing with the same groups as the one it replaces (a piece being dragged) takes its place in the same buffers. The
   * arrays given are drawn from and never written to, so a caller may keep them.
   */
  setStatePreview(id: number, shown: StateDrawing | null, owner = 'door'): void {
    if (shown && this.movePreview(id, owner, shown)) return;
    this.dropState(id, owner);
    if (shown && this.design) {
      const g = new THREE.Group();
      g.name = `door preview ${id}`;
      g.userData.part = id;
      g.userData.drawing = shown;
      const { geometry, looks } = partGeometry(shown, this.paintedOn(this.design, id, shown));
      if (looks.length) {
        const materials = looks.map((l) => this.material(l));
        const mesh = new THREE.Mesh(geometry, materials);
        mesh.name = `state preview ${id}`;
        mesh.userData.looks = materials;
        g.add(mesh);
        this.dressState(id, g);
      } else geometry.dispose();
      this.states.set(`${id}|${owner}`, g);
      this.overlays.add(g);
    }
    this.showDrawn();
  }

  /** Puts drawing `a` in the buffers of the preview `owner` shows of part `id`, when they fit it; whether they did. */
  private movePreview(id: number, owner: string, a: DrawArrays): boolean {
    const g = this.states.get(`${id}|${owner}`);
    const mesh = g?.getObjectByName(`state preview ${id}`) as THREE.Mesh | undefined;
    if (!g || !mesh || !sameGroups(g.userData.drawing as DrawArrays, a)) return false;
    // Arrays of the same lengths: three writes them into the buffers the GPU has.
    for (const [name, array] of attributesOf(a)) {
      const at = mesh.geometry.getAttribute(name) as THREE.BufferAttribute;
      at.array = array;
      at.needsUpdate = true;
    }
    g.userData.drawing = a;
    mesh.geometry.computeBoundingBox();
    mesh.geometry.computeBoundingSphere();
    // The wire and Form's lines are worked out from the corners, and which faces show from the state; the back faces share the geometry.
    if (this.display.shading === 'wireframe' || this.display.shading === 'form' || this.marks) this.dressState(id, g);
    return true;
  }

  /** The world box of what the state previews draw in their parts' places, or null when they draw nothing. */
  statePreviewBox(): Box | null {
    const box = new THREE.Box3();
    for (const g of this.states.values()) {
      const m = g.getObjectByName(`state preview ${g.userData.part as number}`);
      if (m) box.expandByObject(m);
    }
    return box.isEmpty() ? null : { min: box.min.toArray() as unknown as api.Vec3, max: box.max.toArray() as unknown as api.Vec3 };
  }

  /**
   * State preview `g` of part `id` dressed for the display state, as a part's mesh is (DisplayModes): its materials, and
   * its wire or back faces beside it in the group, in place of any it had.
   */
  private dressState(id: number, g: THREE.Group): void {
    const mesh = g.getObjectByName(`state preview ${id}`) as THREE.Mesh | undefined;
    if (!mesh) return;
    this.modes.dropStandalone((g.userData.extras as THREE.Object3D[] | undefined) ?? []);
    const drawing = g.userData.drawing as StateDrawing;
    const wire = this.display.shading === 'wireframe' ? (drawing.wire?.() ?? null) : null;
    const seams = wire && wireIndex(wire, drawing.drawnToFace, drawing.drawnToTri, drawing.triCounts);
    takeLight(mesh.geometry, this.ship?.light(id) ?? null);
    const looks = mesh.userData.looks as THREE.Material[];
    if (this.marks) {
      const own = this.faceRuns(id);
      const { state } = drawing;
      this.alone.mark(mesh, id, {
        drawnToFace: drawing.drawnToFace,
        faces: drawing.triCounts.length,
        runs: () => (state === undefined ? own : [{ at: 0, state, face: 0 }]),
        own: state === undefined || (own.length === 1 && own[0]!.state === state),
        solid: (i) => this.fills(looks[i]),
      });
    }
    const extras = this.modes.dressStandalone(`state preview ${id}`, mesh, this.litLooks(looks), id, seams, this.clearIn(looks));
    if (this.marks) mesh.material = this.byMarks(mesh, mesh.material as THREE.Material[]);
    g.userData.extras = extras;
    if (extras.length) g.add(...extras);
  }

  /** Puts part `id`'s state preview of `owner` away, or of every owner. */
  private dropState(id: number, owner?: string): void {
    if (owner === undefined) {
      for (const key of [...this.states.keys()]) if (this.states.get(key)!.userData.part === id) this.dropState(id, key.slice(key.indexOf('|') + 1));
      return;
    }
    const g = this.states.get(`${id}|${owner}`);
    if (!g) return;
    this.modes.dropStandalone((g.userData.extras as THREE.Object3D[] | undefined) ?? []);
    this.states.delete(`${id}|${owner}`);
    const mesh = g.getObjectByName(`state preview ${id}`) as THREE.Mesh | undefined;
    if (mesh) this.alone.drop(mesh);
    g.removeFromParent();
    g.traverse((o) => {
      const shape = (o as THREE.Mesh).geometry as THREE.BufferGeometry | undefined;
      if (!shape) return;
      takeLight(shape, null);
      shape.dispose();
    });
  }

  /** How the view draws now (setDisplay). */
  get display(): DisplayState {
    return this.modes.state;
  }

  /**
   * Draws in display state `s` (display-modes.ts) until it is called again, kept across designs. Materials change, and
   * lines or faces are added in the overlays; no mesh's `visible` changes, so a hidden part stays hidden and nothing
   * else is. Each overlay group with a `userData.onDisplay` (the edit overlay, the tool preview) is told, so it can
   * draw over everything where the faces no longer hide it. One put there later finds the state in the overlays' own
   * `userData.display`.
   */
  setDisplay(s: DisplayState): void {
    this.modes.set(s);
    this.overlays.userData.display = s;
    this.shipChanged();
    for (const id of this.meshes.keys()) this.dress(id);
    for (const g of this.states.values()) this.dressState(g.userData.part as number, g);
    // The wireframe is drawn as without one texture alone.
    if (this.alone.worn || this.alone.lit) this.showDrawn();
    for (const c of this.overlays.children) (c.userData.onDisplay as ((s: DisplayState) => void) | undefined)?.(s);
    for (const fn of [...this.displayListeners]) fn(s);
  }

  /**
   * Where the wireframe's wire edges come from: the window's document worker, which welds each part as core does
   * (shared/wire-edges.ts); the page never welds for them. Parts already drawn in wireframe ask it now.
   */
  setWireSource(source: WireSource | null): void {
    this.modes.setSource(source);
    if (this.display.shading === 'wireframe') for (const id of this.meshes.keys()) this.dress(id);
  }

  /** Calls `fn` when something drawn later than its change wants the view drawn again (a wire built in idle time). The answer stops it. */
  onRedraw(fn: () => void): () => void {
    this.redrawListeners.add(fn);
    return () => void this.redrawListeners.delete(fn);
  }

  private redrawn(): void {
    for (const fn of [...this.redrawListeners]) fn();
  }

  /** Calls `fn` after each setDisplay (the header's toggles follow the keys and the menu this way). The answer stops it. */
  onDisplay(fn: (s: DisplayState) => void): () => void {
    this.displayListeners.add(fn);
    return () => void this.displayListeners.delete(fn);
  }

  /** Part `id`'s materials for the display state and its hidden faces, and its extras (display-modes.ts). */
  private dress(id: number): void {
    const mesh = this.meshes.get(id);
    const looks = this.lookMaterials.get(id);
    if (!mesh || !looks) return;
    // The running ship is solid whatever the view's display mode is; its wires and back faces are in the overlays, which aren't drawn then.
    if (this.run) {
      mesh.material = looks.map((m) => this.aboard(m as PaintedMaterial));
      return;
    }
    takeLight(mesh.geometry, this.ship?.light(id) ?? null);
    const own = this.gameDrawn.has(id);
    const worn = this.modes.faces(this.litLooks(looks), this.clearIn(looks), own);
    const faces = this.marks && !own ? this.marked(id, mesh, worn) : worn;
    const hidden = this.wholeGroups.get(id)?.faces ?? null;
    mesh.material = hidden ? [...faces, this.offMaterial] : faces;
    this.modes.dress(id, mesh, looks.length, this.mapsOf.get(id)!, hidden, own);
    // What the drawer has beside it is worn as the part is.
    if (own) this.game?.follow(id, mesh);
    this.showModes();
  }

  /** Which of the look materials `looks` the game draws nothing for, their image being clear: Form leaves them out. */
  private clearIn(looks: readonly THREE.Material[]): (look: number) => boolean {
    return (i) => {
      const look = this.lookOf.get(looks[i]!);
      return look !== undefined && this.shownAlpha(look) === 'clear';
    };
  }

  /** Whether what the parts are drawn with goes by which images are see-through: X-Ray's copies are made from the looks, and Form leaves the clear ones out. */
  private get byAlpha(): boolean {
    return this.display.shading === 'form' || (this.display.xray && this.display.shading !== 'wireframe');
  }

  /** The display modes' group in the overlays only while it holds something. */
  private showModes(): void {
    if (this.modes.group.children.length) this.overlays.add(this.modes.group);
    else this.modes.group.removeFromParent();
  }

  /** Whether part `id` is drawn: neither left out by setShown nor hidden by hideParts. */
  private drawn(id: number): boolean {
    if (this.run) return !this.run.dropped.has(id) && !this.run.standing.has(id);
    // The game's side shows no texture, so it goes while one shows alone.
    if (this.marks && this.alone.on && this.onlyFor === 'texture' && this.gameDrawn.has(id)) return false;
    return !this.hidden.has(id) && !this.off.has(id) && !this.away.has(id) && !this.hasState(id) && !this.unseen(id);
  }

  /** Whether part `id` isn't there on a finished ship while the ship is drawn as one: an icon, a spot, a light bulb. The game's side shows when it is asked for. */
  private unseen(id: number): boolean {
    return this.ship !== null && !this.ship.seen.has(id) && !this.gameDrawn.has(id);
  }

  private showDrawn(): void {
    for (const [id, mesh] of this.meshes) {
      mesh.visible = this.drawn(id);
      this.modes.follow(id, mesh);
      this.alone.follow(mesh, mesh.visible);
      if (this.gameDrawn.has(id)) this.game?.follow(id, mesh);
    }
    // A state preview is left out with its part (hidden with the game's flag, or outside local view).
    for (const g of this.states.values()) {
      g.visible = !this.off.has(g.userData.part as number);
      const mesh = g.getObjectByName(`state preview ${g.userData.part as number}`) as THREE.Mesh | undefined;
      if (mesh) this.alone.follow(mesh, g.visible);
    }
    this.showAlone();
    this.followLines();
    if (this.ship) this.looker?.follow();
  }

  /** The planes setClipPlanes set (none at first), for the offscreen passes to clip by as the drawn parts are. */
  clipPlanes(): readonly THREE.Plane[] {
    return this.planes;
  }

  /** `m`, made for one offscreen pass, with the glass left out. */
  cutForPass<M extends THREE.Material>(m: M): M {
    return this.marks && this.alone.on ? this.alone.cut(m) : m;
  }

  // ------------------------------------------------------------ one texture alone (only-texture.ts)

  /**
   * Shows these faces as they are and all others as clear glass; null: the whole ship. Kept across steps until it is called again. Whoever
   * shows faces alone has the glass from then on, and only its owner takes it away: null from another does nothing.
   */
  setOnly(faces: readonly api.UvSelection[] | null, by: GlassOwner): void {
    if (!faces && this.onlyFor !== by) return;
    this.onlyFor = faces ? by : null;
    this.passed = new Set();
    if (!faces && !this.alone.on) return;
    this.alone.setOnly(faces);
    this.markAll();
  }

  /**
   * The other way about: these faces are clear glass and all others show, new ones too; null: the whole ship. Clicks go through the glass to
   * what is behind it, and through the parts of `through` also where nothing is. An open texture that shows alone keeps the glass.
   */
  setGlass(faces: readonly api.UvSelection[] | null, through: ReadonlySet<number>, by: GlassOwner): void {
    if (this.onlyFor !== by && (!faces || this.onlyFor !== null)) return;
    this.onlyFor = faces ? by : null;
    this.passed = faces ? through : new Set();
    this.alone.setOnly(faces, true);
    this.markAll();
  }
  /** Whether a click never takes part `id`'s glass (setGlass). */
  passes(id: number): boolean {
    return this.passed.has(id) && this.alone.on;
  }

  /** Who had some faces show alone (setOnly), or others be glass (setGlass); null while the whole ship shows. */
  get onlyBy(): GlassOwner | null {
    return this.onlyFor;
  }

  /** Whether some faces show alone. The wireframe and Preview draw the whole ship all the same. */
  get only(): boolean {
    return this.alone.on;
  }

  /** Lights faces, by part one number a stored face of its shown state; the rest dims. `lines`: their outline, 6 numbers an edge. It has an owner as the glass has. */
  setLit(l: LitFaces | null, by: GlassOwner): void {
    if (!l && this.litFor !== by) return;
    this.litFor = l ? by : null;
    if (l === this.alone.lit) return;
    const was = this.alone.worn;
    this.alone.setLit(l);
    if (this.alone.worn !== was) return this.markAll();
    this.showAlone();
    this.followLines();
    this.redrawn();
  }

  /** Whether that face, by the view's numbering, is glass now: picks and passes go through it. */
  glass(id: number, face: number): boolean {
    const mesh = this.marks ? this.meshes.get(id) : undefined;
    return mesh !== undefined && this.alone.glass(mesh, face);
  }

  /** Whether all that part `id` draws with look `materialIndex` is glass now. */
  glassLook(id: number, materialIndex: number): boolean {
    const mesh = this.marks && this.alone.on ? this.meshes.get(id) : undefined;
    return mesh !== undefined && !this.alone.shows(mesh, materialIndex);
  }

  /** How many edges the outline of the lit faces has now: none of a part that is out of sight, or being dragged. */
  get litEdges(): number {
    return this.outlines ? this.alone.edges : 0;
  }

  /** Which faces of the part the view's faces of part `id` are, run by run; none when it isn't drawn. */
  faceRuns(id: number): readonly FaceRun[] {
    const maps = this.mapsOf.get(id);
    if (!maps || !this.design) return [];
    let runs = this.faceRunsOf.get(maps);
    if (!runs) this.faceRunsOf.set(maps, (runs = runsOfFaces(this.design, id, maps.triCounts.length)));
    return runs;
  }

  /** The way the view's face `face` of part `id` looks, by its first drawn triangle; null for one that isn't drawn. */
  faceWay(id: number, face: number): api.Vec3 | null {
    const maps = this.mapsOf.get(id);
    const at = this.meshes.get(id)?.geometry.getAttribute('position');
    if (!maps || !at) return null;
    let first = this.firstTris.get(maps);
    if (!first) {
      first = new Int32Array(maps.triCounts.length).fill(-1);
      for (let t = maps.drawnToFace.length - 1; t >= 0; t--) first[maps.drawnToFace[t]!] = t;
      this.firstTris.set(maps, first);
    }
    const t = first[face] ?? -1;
    if (t < 0) return null;
    const [a, b, c] = [0, 1, 2].map((k) => new THREE.Vector3().fromBufferAttribute(at, 3 * t + k)) as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
    const n = b.sub(a).cross(c.sub(a)).normalize();
    return [n.x, n.y, n.z];
  }

  /** One of each thing that one texture alone is drawn with and the whole ship isn't, standing nowhere: for its programs to be built before the first texture is opened (Viewport.buildAhead). */
  aloneAhead(): THREE.Object3D[] {
    const looks = new Map<THREE.Material, THREE.BufferGeometry>();
    for (const [id, mesh] of this.meshes) {
      for (const m of this.litLooks(this.lookMaterials.get(id) ?? [])) if (m instanceof PaintedMaterial) looks.set(m, mesh.geometry);
    }
    return [...this.alone.ahead(), ...[...looks].map(([m, g]) => new THREE.Mesh(g, this.alone.wear(m)))];
  }

  /** Whether the parts are drawn by what shows and what is lit now: the wireframe and the running ship are drawn as without. */
  private get marks(): boolean {
    return this.alone.worn && this.run === null && this.display.shading !== 'wireframe';
  }

  /** Whether the outline of what is lit is drawn: with the marks, and with an outline that dims nothing (LitFaces.dims). */
  private get outlines(): boolean {
    return (this.alone.worn || this.alone.lit !== null) && this.run === null && this.display.shading !== 'wireframe';
  }

  /** Marks part `id`'s corners as they show, and gives the materials for it: `worn` by those marks. */
  private marked(id: number, mesh: THREE.Mesh, worn: readonly THREE.Material[]): THREE.Material[] {
    const maps = this.mapsOf.get(id)!;
    const looks = this.lookMaterials.get(id)!;
    this.alone.mark(mesh, id, {
      drawnToFace: maps.drawnToFace,
      faces: maps.triCounts.length,
      runs: () => this.faceRuns(id),
      own: true,
      solid: (i) => this.fills(looks[i]),
    });
    return this.byMarks(mesh, worn);
  }

  /** A look that is all glass draws nothing; the others draw each corner by its mark. */
  private byMarks(mesh: THREE.Mesh, worn: readonly THREE.Material[]): THREE.Material[] {
    return worn.map((m, i) => (this.alone.shows(mesh, i) ? this.alone.wear(m) : this.offMaterial));
  }

  /** Whether look material `m` hides what is behind it in the game: what is see-through there, or draws nothing, makes no glass. */
  private fills(m: THREE.Material | undefined): boolean {
    if (!m || m.transparent) return false;
    const look = this.lookOf.get(m);
    return !look || this.shownAlpha(look) !== 'clear';
  }

  /** Every part's corners marked anew, and all that goes by them. */
  private markAll(): void {
    if (!this.run) {
      for (const id of this.meshes.keys()) this.dress(id);
      for (const g of this.states.values()) this.dressState(g.userData.part as number, g);
      this.showDrawn();
    }
    this.redrawn();
  }

  /** The glass and the outline in the overlays only while they are drawn. */
  private showAlone(): void {
    if (!this.outlines) return void this.alone.group.removeFromParent();
    if (!this.alone.group.parent) this.overlays.add(this.alone.group);
  }

  /** The outline of the lit faces without the parts that are out of sight or being dragged: their edges are where they were. */
  private followLines(): void {
    if (!this.alone.lit) return;
    const still = this.preview.size === 0 && this.ownPositions.size === 0;
    this.alone.showLines((id) => this.meshes.has(id) && this.drawn(id) && !this.preview.has(id) && !this.ownPositions.has(id), still);
  }

  /** The looks changed in place (a picture arrived, its alpha is known): the copies worn over them follow. */
  private wearOver(): void {
    if (this.marks) this.markAll();
  }

  /** Clips every part's material by `planes`: the cut views' planes (view/cut-view.ts: the floor view, height cut and clipping box). */
  setClipPlanes(planes: THREE.Plane[]): void {
    this.planes = planes;
    for (const m of [...this.materials.values(), ...this.shipOf.values()]) {
      m.clippingPlanes = planes;
      m.needsUpdate = true;
    }
    this.modes.setClipPlanes(planes);
    // Overlay groups with their own materials (the door marks) clip by the same planes.
    for (const c of this.overlays.children) (c.userData.onClip as ((p: readonly THREE.Plane[]) => void) | undefined)?.(planes);
    this.alone.clip(planes);
  }

  // ------------------------------------------------------------ the running ship (preview/ship-running.ts, preview/aboard-light.ts)

  /** Whether Preview runs the ship: the viewport then draws nothing of the editor's, the overlays neither. */
  get running(): boolean {
    return this.run !== null;
  }

  /**
   * Draws the ship as it runs until endRun: every part whole and solid but `dropped`, whatever is hidden, cut, seen through or
   * previewed in the editor, and in the faces' aboard copies. Nothing is built: the meshes and their buffers are the ones there
   * are, and the user's settings aren't touched. The design's steps must be held back meanwhile (StepGate.hold).
   */
  beginRun(dropped: Iterable<number>): void {
    if (this.run) this.endRun();
    const hiddenFaces = new Map([...this.wholeGroups].map(([id, w]) => [id, w.faces]));
    for (const id of hiddenFaces.keys()) this.setHiddenFaces(id, null);
    this.run = { dropped: new Set(dropped), standing: new Map(), made: new Map(), places: new Map(), light: null, hiddenFaces };
    this.followLooks();
    this.root.add(this.runGroup);
    this.dressAll();
  }

  /** The editor's picture again, as its settings have it now. Without a run: nothing. */
  endRun(): void {
    const run = this.run;
    if (!run) return;
    this.runGroup.clear();
    this.runGroup.removeFromParent();
    for (const mesh of run.made.values()) {
      takeLight(mesh.geometry, null); // shared with the ship's own meshes: not to be freed with this one
      mesh.geometry.dispose();
    }
    for (const mesh of this.meshes.values()) takeLight(mesh.geometry, null);
    this.surroundings = null;
    this.run = null;
    this.dressAll();
    // The look may have been turned on or off meanwhile.
    this.shipChanged();
    for (const [id, faces] of run.hiddenFaces) this.setHiddenFaces(id, faces);
  }

  private dressAll(): void {
    for (const [id, mesh] of this.meshes) {
      this.dress(id);
      this.place(mesh, id);
    }
    this.showDrawn();
  }

  /**
   * Draws part `id` of the running ship in state `state`: `arrays` gives its drawing the first time the state is asked for, null for a
   * state that shows nothing. With `state` null, as the design has it.
   */
  setStanding(id: number, state: number | null, arrays?: () => DrawArrays | null): void {
    const run = this.run;
    if (!run) return;
    const was = run.standing.get(id);
    was?.removeFromParent();
    run.standing.delete(id);
    if (state !== null) {
      const key = `${id}|${state}`;
      let mesh = run.made.get(key) ?? null;
      const a = mesh ? null : (arrays?.() ?? null);
      if (a?.groups.length) {
        const { geometry, looks } = partGeometry(a);
        mesh = new THREE.Mesh(geometry, looks.map((l) => this.aboard(this.material(l))));
        mesh.name = `part ${id}, state ${state}`;
        mesh.userData.partId = id;
        run.made.set(key, mesh);
      }
      if (mesh) {
        if (run.light) takeLight(mesh.geometry, run.light(id));
        this.runGroup.add(mesh);
      }
      run.standing.set(id, mesh);
    }
    const own = this.meshes.get(id);
    if (own) own.visible = this.drawn(id);
  }

  /** Stands part `id` of the running ship at `m`, from where its faces are stored. */
  setPlace(id: number, m: THREE.Matrix4): void {
    if (!this.run) return;
    this.run.places.set(id, m);
    const mesh = this.meshes.get(id);
    if (mesh) this.place(mesh, id);
  }

  /** Draws `o` in the running ship's frame until endRun or its own removal. A ray for parts mustn't meet it: its owner sees to that. */
  addToRun(o: THREE.Object3D): void {
    if (this.run) this.runGroup.add(o);
  }

  /** What lights each part of the running ship from now on. A light whose own numbers change needs no call. */
  setLights(of: (part: number) => RoomLight): void {
    const run = this.run;
    if (!run) return;
    run.light = of;
    this.relight(new Set([...this.meshes.keys(), ...run.standing.keys()]));
  }

  /** Parts `ids` ask again what lights them. */
  relight(ids: Iterable<number>): void {
    const run = this.run;
    if (!run?.light) return;
    for (const id of ids) {
      for (const mesh of [this.meshes.get(id), run.standing.get(id)]) if (mesh) takeLight(mesh.geometry, run.light(id));
    }
  }

  /** The part of the running ship a ray meets first, as it is drawn now, and how far off; null for none. */
  runHit(ray: THREE.Ray): { readonly part: number; readonly distance: number } | null {
    this.root.updateMatrixWorld(true);
    const caster = new THREE.Raycaster();
    caster.ray.copy(ray);
    for (const h of caster.intersectObject(this.root, true)) {
      const mesh = h.object as THREE.Mesh;
      const part = mesh.userData.partId as unknown;
      if (typeof part !== 'number' || !mesh.visible) continue;
      const mats = mesh.material as THREE.Material[];
      const look = this.lookOf.get(mats[h.face?.materialIndex ?? 0]!);
      if (look && this.shownAlpha(look) === 'clear') continue;
      return { part, distance: h.distance };
    }
    return null;
  }

  /** Look material `m`'s copy lit as aboard. The cut's planes don't clip it. */
  private aboard(m: PaintedMaterial): PaintedMaterial {
    let c = this.aboardOf.get(m);
    if (c) return c;
    c = m.clone();
    c.aboard = true;
    c.clippingPlanes = null;
    c.userData.solidOpaque = m.userData.solidOpaque;
    this.aboardOf.set(m, c);
    const look = this.lookOf.get(m);
    if (look) this.lookOf.set(c, look);
    return c;
  }

  /** The copies lit another way take what their looks show now: a picture that has arrived, and how it is blended. */
  private followLooks(): void {
    for (const [m, c] of [...this.aboardOf, ...this.shipOf]) {
      c.userData.solidOpaque = m.userData.solidOpaque;
      if (c.map === m.map && c.alphaTest === m.alphaTest && c.transparent === m.transparent && c.depthWrite === m.depthWrite) continue;
      c.map = m.map;
      c.color.copy(m.color);
      c.alphaTest = m.alphaTest;
      c.transparent = m.transparent;
      c.depthWrite = m.depthWrite;
      c.needsUpdate = true;
    }
  }

  dispose(): void {
    this.endRun();
    this.markers.clear();
    this.markerGeometry.dispose();
    this.markerMaterial.dispose();
    this.occludeFrontMat.dispose();
    this.occludeDoubleMat.dispose();
    this.offMaterial.dispose();
    this.clearParts();
    this.clearMaterials();
    this.modes.dispose();
    this.alone.dispose();
    this.preview.clear();
    this.textures.clear();
    this.design = null;
  }

  // ---------------------------------------------------------------- internals

  /** Draws part `id` when the game shows it; false when it shows nothing. */
  private build(d: api.Design, id: number): boolean {
    const game = this.game?.wants(d).has(id) ? this.game.draw(d, id) : null;
    if (game) {
      this.gameDrawn.set(id, game.thin);
      // No looks of the palette's: a new picture or another icon set leaves it as it is.
      this.stand(id, game.geometry, [game.material], game.maps);
      return true;
    }
    const asShip = this.ship?.other.has(id) === true;
    const arrays = asShip ? questions.lookPart(drawing(d), id) : questions.drawPart(drawing(d), id);
    if (!arrays?.groups.length) return false;
    const { geometry, looks, maps, themed } = partGeometry(arrays, {
      ...this.paintedOn(d, id, arrays),
      // A part is drawn again when it changes, so the design shown when this is asked holds it as drawn.
      toPoint: () => (this.design ? (asShip ? questions.lookToPoint : questions.drawnToPoint)(drawing(this.design), id) : null),
    });
    this.looksOf.set(id, looks);
    this.themedOf.set(id, themed);
    this.stand(id, geometry, looks.map((l) => this.material(l)), maps);
    return true;
  }

  /** The picture of its own that part `id`'s drawing shows, and whether the part is drawn as a decal. */
  private paintedOn(d: api.Design, id: number, a: DrawArrays): { own: { key: string; part: number } | null; decal: boolean } {
    const onShip = this.ship?.pictures.get(id);
    const pic = !a.groups.some((g) => g.own) ? null : onShip !== undefined ? { key: onShip } : api.ownPicture(d, id, { iconParts: this.icons });
    // Every own-textured part but the turret is an AuScScreen, which the designer draws as a decal (core's render/scene.ts place()).
    const decal = isDecal(d, id) || (api.ownPicture(d, id) !== null && api.partTypeName(api.getPart(d, id)!.type) !== 'Turret');
    return { own: pic ? { key: pic.key, part: id } : null, decal };
  }

  /** Puts part `id`'s mesh in the ship, dressed and placed. */
  private stand(id: number, geometry: THREE.BufferGeometry, materials: THREE.Material[], maps: DrawnMaps): void {
    const mesh = new THREE.Mesh(geometry, materials);
    mesh.name = `part ${id}`;
    mesh.userData.partId = id;
    mesh.matrixAutoUpdate = false;
    mesh.visible = this.drawn(id);
    this.meshes.set(id, mesh);
    this.mapsOf.set(id, maps);
    this.lookMaterials.set(id, materials);
    this.root.add(mesh);
    this.dress(id);
    this.place(mesh, id);
  }

  private place(mesh: THREE.Mesh, id: number): void {
    const m = this.run ? this.run.places.get(id) : this.preview.get(id);
    if (m) mesh.matrix.copy(m);
    else mesh.matrix.identity();
    mesh.matrixWorldNeedsUpdate = true;
    this.modes.follow(id, mesh);
    this.alone.follow(mesh, mesh.visible);
    if (this.gameDrawn.has(id)) this.game?.follow(id, mesh);
  }

  /** Removes part `id`'s mesh; whether it had one. `keepExtras`: its display-mode extras stay until it is dressed again. */
  private drop(id: number, keepExtras = false): boolean {
    const mesh = this.meshes.get(id);
    // A state preview goes with its part's old mesh: a rebuild draws the part as stored again.
    this.dropState(id);
    if (!mesh) return false;
    this.root.remove(mesh);
    this.alone.drop(mesh);
    takeLight(mesh.geometry, null);
    mesh.geometry.dispose();
    this.ownPositions.delete(id);
    this.tiles.delete(id);
    this.ownCorners.delete(id);
    this.wholeGroups.delete(id);
    this.meshes.delete(id);
    this.looksOf.delete(id);
    this.themedOf.delete(id);
    this.mapsOf.delete(id);
    this.faceTris.delete(id);
    this.lookMaterials.delete(id);
    if (this.gameDrawn.delete(id)) this.game?.follow(id, null);
    if (!keepExtras) {
      this.modes.drop(id);
      this.showModes();
    }
    return true;
  }

  /**
   * Whether a ray passing through material `materialIndex` of part `id` goes on through it: the face's image is fully
   * transparent, so the game draws nothing there (an invisible walk-through hull), or the face is one edit mode hides
   * (setHiddenFaces). False while the image is undecoded.
   */
  seesThrough(id: number, materialIndex: number | undefined): boolean {
    // The faces setHiddenFaces leaves out: nothing is drawn there.
    if (materialIndex !== undefined && this.wholeGroups.has(id) && materialIndex === this.lookMaterials.get(id)?.length) return true;
    const look = materialIndex === undefined ? undefined : this.looksOf.get(id)?.[materialIndex];
    return !!look && this.shownAlpha(look) === 'clear';
  }

  /**
   * Call when textures have arrived (a library texture from the worker, an image decoded or failed): each material takes
   * what its slot shows now (a failed image's slot its library texture) and its alpha is set to match, X-Ray's copies
   * made again.
   */
  texturesArrived(): void {
    for (const [key, mat] of this.materials) {
      const look = this.materialLooks.get(key)!;
      const tex = this.slotTexture(look);
      mat.userData.source = this.lookSource(look);
      if (tex === mat.map) continue;
      mat.map = tex;
      mat.color.set(tex ? VIEW_COLOURS.textureTint : GREY);
      mat.needsUpdate = true;
    }
    this.refreshAlpha();
  }

  /** Own looks with no picture yet ask for it again (an answer that came back stale was dropped). */
  private refreshOwn(): void {
    let took = false;
    for (const [key, mat] of this.materials) {
      const look = this.materialLooks.get(key)!;
      if (!look.own || mat.map) continue;
      const tex = this.slotTexture(look);
      if (!tex) continue;
      mat.map = tex;
      mat.userData.source = this.lookSource(look);
      mat.color.set(VIEW_COLOURS.textureTint);
      mat.needsUpdate = true;
      this.setAlpha(mat, look);
      took = true;
    }
    this.followLooks();
    // The copies worn for one texture alone are made from these: only a picture that came is a reason to make them anew.
    if (took) this.wearOver();
  }

  /**
   * A Sketch whose image couldn't be read is read again at a design change (its file may be back), as a load does. Its
   * faces go on showing their slot until the answer comes.
   */
  private retryOwn(): void {
    const missed = this.textures.ownRetry?.();
    if (!missed?.size) return;
    for (const looks of this.looksOf.values()) for (const l of looks) if (l.own && missed.has(l.own.key)) this.textures.own?.(l.own.key, l.own.part, this.icons);
  }

  /** What look `look` shows, as the parity check reads it: the part's own picture, or its slot's source (a Sketch whose image can't be read shows its slot). */
  private lookSource(look: FaceLook): api.SlotSource | { kind: 'own'; key: string } {
    if (look.own && !this.textures.ownFailed?.(look.own.key)) return { kind: 'own', key: look.own.key };
    return this.sources[look.slot] ?? { kind: 'none' };
  }

  /** Call when a texture has decoded: its alpha is known now, so its materials are set to match. */
  refreshAlpha(): void {
    for (const [key, mat] of this.materials) this.setAlpha(mat, this.materialLooks.get(key)!);
    this.followLooks();
    // X-Ray's copies were made from the looks as they were: made again.
    if (this.byAlpha) {
      this.modes.looksChanged();
      for (const id of this.meshes.keys()) this.dress(id);
      for (const g of this.states.values()) this.dressState(g.userData.part as number, g);
    }
    this.wearOver();
  }

  private clearParts(): void {
    this.setCopyPreview([], null);
    for (const id of this.ids()) this.drop(id);
    for (const g of [...this.states.values()]) this.dropState(g.userData.part as number);
  }

  private clearMaterials(): void {
    for (const m of [...this.materials.values(), ...this.aboardOf.values(), ...this.shipOf.values()]) m.dispose();
    this.aboardOf.clear();
    this.shipOf.clear();
    this.materials.clear();
    this.materialLooks.clear();
    this.modes.looksChanged();
  }

  /**
   * The library id look `look`'s slot shows now: its own, or its image's fallback when the image failed to decode or is
   * empty. Null for an image (also while it still decodes, when the slot shows no library texture) or for nothing.
   */
  private libraryId(look: FaceLook): number | null {
    const src = this.sources[look.slot];
    if (!src || src.kind === 'none') return null;
    if (src.kind === 'library') return src.id;
    // An image still decoding draws no library texture (it would flash the wrong picture); only a failed or empty one does.
    return this.imageAsked(look.slot) ? null : src.fallback.id;
  }

  /** Whether image slot `slot` has an image to try, one that hasn't failed to decode. */
  private imageAsked(slot: number): boolean {
    const png = this.design?.palette[slot]?.image;
    return !!png && png.length > 0 && !this.textures.failed?.(slot);
  }

  /**
   * What look `look`'s slot draws now: its image, or the library texture it shows (an image that failed shows its fallback's, slot 1 the plate); null
   * while that library texture is on its way or the image is decoding (the plain gray), or for a slot with no palette entry. An image's texture
   * carries its slot's source in userData.source and repeats both ways.
   */
  private slotTexture(look: FaceLook): THREE.Texture | null {
    if (look.own && isLive(look.own.key)) return this.ship?.live(look.own.key) ?? null;
    if (look.own && !this.textures.ownFailed?.(look.own.key)) return this.textures.own?.(look.own.key, look.own.part, look.own.key.startsWith('ship:') ? 'ship' : this.icons) ?? null;
    const src = this.sources[look.slot];
    if (!src || src.kind === 'none') return null;
    // The image is asked for first, so its decode starts with the first draw; texturesArrived puts it on once it lands.
    const tex = src.kind === 'image' && this.imageAsked(look.slot) ? this.textures.texture(look.slot, this.design!.palette[look.slot]!.image as Uint8Array) : null;
    const id = this.libraryId(look);
    if (id !== null) return this.textures.library?.(id) ?? null;
    // Still decoding: the plain gray, not the image's empty map, until texturesArrived puts the image on.
    if (src.kind === 'image' && this.textures.decoding?.(look.slot)) return null;
    if (tex) {
      tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.userData.source = src;
    }
    return tex;
  }

  /** What the texture look `look` draws holds (alphaKindOf); null while it isn't known. */
  private shownAlpha(look: FaceLook): AlphaKind | null {
    if (look.own && isLive(look.own.key)) return this.ship?.live(look.own.key) ? 'opaque' : null;
    if (look.own && !this.textures.ownFailed?.(look.own.key)) return this.textures.ownAlpha?.(look.own.key) ?? null;
    const id = this.libraryId(look);
    if (id !== null) return this.textures.libraryAlpha?.(id) ?? null;
    if (this.sources[look.slot]?.kind !== 'image' || this.textures.decoding?.(look.slot)) return null;
    return this.textures.alpha?.(look.slot) ?? null;
  }

  /**
   * The game's alpha rule (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:75-76): a texel at or below DISCARD_ALPHA is dropped, any other is drawn, at texel
   * alpha x face opacity where the face is blended (blendsOf) and else solid. Three's alphaTest drops a pixel whose alpha (texel alpha x opacity) is below it, so it is
   * set to DISCARD_ALPHA x opacity, which puts the cut on the texel alone, as the game cuts it (a built-in test, not
   * an onBeforeCompile discard: no shader to keep in step with three). A blended face writes no depth.
   */
  private setAlpha(mat: PaintedMaterial, look: FaceLook): void {
    const opacity = Math.min(1, Math.max(0, look.opacity));
    const textured = mat.map !== null;
    const alpha = textured ? this.shownAlpha(look) : null;
    const alphaTest = textured ? DISCARD_ALPHA * opacity : 0;
    const transparent = blendsOf(opacity, look.decal === true, alpha);
    if ((alphaTest > 0) !== (mat.alphaTest > 0) || transparent !== mat.transparent) mat.needsUpdate = true;
    mat.alphaTest = alphaTest;
    mat.transparent = transparent;
    mat.depthWrite = !transparent;
    mat.userData.solidOpaque = !transparent && opacity >= 1 && look.decal !== true && (!textured || alpha === 'opaque');
  }

  /**
   * Stamps depth = 0.0 into the currently bound far-stage target for strictly opaque ship surfaces
   * so hardware Early-Z skips occluded planet terrain, ocean, and atmosphere pixels behind solid floors/walls.
   */
  drawOpaqueOccluders(renderer: THREE.WebGLRenderer, camera: THREE.Camera): void {
    if (!this.root.visible) return;
    this.root.updateMatrixWorld(false);
    this.occludeScene.onAfterRender = (r, s, cam) => {
      this.occludeProjScreen.multiplyMatrices(cam.projectionMatrix, cam.matrixWorldInverse);
      this.occludeFrustum.setFromProjectionMatrix(this.occludeProjScreen);
      const gl = r.getContext();
      gl.depthRange(0, 0);
      try {
        for (const child of this.root.children) {
          if (!child.visible || !(child instanceof THREE.Mesh) || typeof child.userData.partId !== 'number') continue;
          const geom = child.geometry;
          if (!geom) continue;
          if (child.frustumCulled && !this.occludeFrustum.intersectsObject(child)) continue;
          child.modelViewMatrix.multiplyMatrices(cam.matrixWorldInverse, child.matrixWorld);
          const mat = child.material;
          if (Array.isArray(mat)) {
            const groups = geom.groups;
            for (let i = 0; i < groups.length; i++) {
              const g = groups[i]!;
              const m = mat[g.materialIndex ?? 0];
              if (!m || m.userData?.solidOpaque !== true) continue;
              r.renderBufferDirect(
                cam,
                s,
                geom,
                m.side === THREE.DoubleSide ? this.occludeDoubleMat : this.occludeFrontMat,
                child,
                g,
              );
            }
          } else if (mat && mat.userData?.solidOpaque === true) {
            r.renderBufferDirect(
              cam,
              s,
              geom,
              mat.side === THREE.DoubleSide ? this.occludeDoubleMat : this.occludeFrontMat,
              child,
              null as unknown as THREE.GeometryGroup,
            );
          }
        }
      } finally {
        gl.depthRange(0, 1);
      }
    };
    const prevAutoClear = renderer.autoClear;
    renderer.autoClear = false;
    try {
      renderer.render(this.occludeScene, camera);
    } finally {
      this.occludeScene.onAfterRender = () => undefined;
      renderer.autoClear = prevAutoClear;
    }
  }

  private material(look: FaceLook): PaintedMaterial {
    const key = lookKey(look);
    let mat = this.materials.get(key);
    if (mat) return mat;
    const tex = this.slotTexture(look);
    const color = tex ? new THREE.Color(VIEW_COLOURS.textureTint) : new THREE.Color(GREY);
    const opacity = Math.min(1, Math.max(0, look.opacity));
    mat = new PaintedMaterial({
      color,
      map: tex,
      // The designer draws its plain own pass (the turret's) with culling off (OpenShoresMain@ae5f268
      // src/lib/atom/entities/design/dadesigner.cpp:4636-4640); every other look culls back faces.
      side: look.own && !look.decal ? THREE.DoubleSide : THREE.FrontSide,
      // Where it is see-through (setAlpha) the game draws it once, not the far side first and then the near.
      forceSinglePass: true,
      opacity,
      clippingPlanes: this.planes,
      // The designer's own-texture decals: polygon offset -1, -1 and GL_LEQUAL (OpenShoresMain@ae5f268
      // src/lib/atom/entities/design/dadesigner.cpp:4642-4658), so a screen or icon wins on the face it sits on.
      ...(look.decal ? { polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1, depthFunc: THREE.LessEqualDepth } : {}),
    });
    // The face's self-illumination lifts the view's light toward white, as the game's does (PaintedMaterial).
    mat.selfIllumination = Math.min(1, Math.max(0, look.glow));
    // A surface effect: its own program, and the frame the effect shows now (none until the source has it).
    if (look.effect) {
      mat.effect = true;
      mat.effectMap = this.effects?.texture(look.effect) ?? null;
      mat.effectLit = mat.effectMap !== null && this.effects?.lit?.(look.effect) === true;
    }
    // The slot's whole source (an image's fallback, slot 1's plate), or the own picture's, whatever the map shows now: the parity check reads it.
    mat.userData.source = this.lookSource(look);
    this.setAlpha(mat, look);
    this.materials.set(key, mat);
    this.materialLooks.set(key, look);
    this.lookOf.set(mat, look);
    return mat;
  }
}
