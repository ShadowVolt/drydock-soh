// SPDX-License-Identifier: MIT
// The game's side of a ship: the parts nobody sees on the finished one. View › Show Game Parts shows them on every tab,
// inside and on the hull, each kind in its color; off, they are neither drawn, picked nor listed. ShownParts
// (part-flags.ts) leaves them out of the drawing and the picks, and the lists ask `gameKinds`.
import * as THREE from 'three';
import { showPartNumbers } from './part-names';
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import type { ActionRegistry } from '../actions/registry';
import type { GamePartsControl } from '../workspaces';
import { partRows, type PartRow } from './part-rows';
import { VIEW_COLOURS } from '../theme';
import { alphaKindOf, type DrawnMaps, type GameDrawer, type GameDrawing, type ShipScene } from './ship-scene';

/**
 * Walked spaces, crew paths and ladders, barriers, hull voids, switch points, the bare places of crew, hull that is fully
 * see-through by its faces, and parts Drydock added for volume alone and marked so. A seat's or berth's model is furniture, and no game part.
 * A switch point names no part of `gameKinds`: it belongs to its door, which is the user's, so it is only drawn.
 */
export type HiddenKind = 'walked' | 'path' | 'barrier' | 'hullVoid' | 'switch' | 'seat' | 'clearHull' | 'volume';
export const HIDDEN_KINDS: readonly HiddenKind[] = Object.freeze(['walked', 'path', 'barrier', 'hullVoid', 'switch', 'seat', 'clearHull', 'volume'] as const);

const T = api.PART_TYPES;
/** The kinds a part's type settles by itself. */
const BY_TYPE: ReadonlyMap<number, HiddenKind> = new Map<number, HiddenKind>([
  [T.RoomVoid, 'walked'],
  [T.PathWalk, 'path'],
  [T.PathLadder, 'path'],
  [T.Barrier, 'barrier'],
  [T.HullVoid, 'hullVoid'],
  [T.EnvironmentVoid, 'hullVoid'],
  ...[T.BerthCapt, T.BerthCrew, T.BerthOfficer, T.BerthPassenger, T.BerthTroop, T.TroopPost, T.CitizenPost, T.LivestockPost].map((t): [number, HiddenKind] => [t, 'seat']),
]);

const kept = new WeakMap<api.Design, { readonly asOf: number; readonly kinds: ReadonlyMap<number, HiddenKind> }>();

/** The kind of each part that is the game's, by id; a part not in it is the user's. Kept by the design, as a design never changes. */
export function gameKinds(d: api.Design, _c: api.Companion): ReadonlyMap<number, HiddenKind> {
  const had = kept.get(d);
  if (had?.asOf === learned) return had.kinds;
  const clear = clearSlots(d);
  const kinds = new Map<number, HiddenKind>();
  const volume = new Set(api.volumeParts(d));
  for (const p of partRows(d)) {
    const k = BY_TYPE.get(p.type) ?? (volume.has(p.id) ? 'volume' : undefined) ?? (p.type === T.Hull && seenThrough(d, p, clear) ? 'clearHull' : undefined);
    if (k) kinds.set(p.id, k);
    // Of two parts with one id the last counts, as everywhere.
    else kinds.delete(p.id);
  }
  kept.set(d, { asOf: learned, kinds });
  return kinds;
}

// ------------------------------------------------------------------ hull nobody sees

/** Whether a hull's faces all draw nothing: each has opacity 0, or shows a picture that is clear all over (`clear`, slots a bit each). */
function seenThrough(d: api.Design, p: PartRow, clear: number): boolean {
  // A face with a surface effect is drawn with the effect's own alpha, however clear it is (OpenShoresMain@063e763
  // src/lib/graphics/resources/shaders/Sc.f.glsl, effectApply 2): a flame or a field standing in the air is seen.
  if (p.effects !== 0) return false;
  const { opacity, count } = opacityOf(d, p.id);
  if (count === 0 || opacity === null) return false;
  if (opacity === 0) return true;
  const slots = p.slots;
  if ((slots & clear) === 0) return false;
  if (opacity !== 'mixed' || (slots & ~clear) === 0) return (slots & ~clear) === 0;
  // Some faces by their opacity and the rest by their picture: only the drawing tells which are which.
  const groups = questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, p.id)?.groups ?? [];
  return groups.length > 0 && groups.every((g) => g.opacity <= 0 || ((clear >>> g.slot) & 1) === 1);
}

type Opacity = { readonly opacity: number | 'mixed' | null; readonly count: number };
/** By the part, which a step that leaves it alone keeps. */
const opacities = new WeakMap<object, Opacity>();
function opacityOf(d: api.Design, id: number): Opacity {
  const part = api.getPart(d, id);
  let o = part ? opacities.get(part) : undefined;
  if (!o) {
    const { opacity, count } = questions.finishValues({ design: d, companion: api.EMPTY_COMPANION }, [{ part: id }]);
    o = { opacity, count };
    if (part) opacities.set(part, o);
  }
  return o;
}

/** Whether each picture met is clear all over; null while it is being read. By its bytes, which stay the same object from step to step. */
const pictures = new WeakMap<Uint8Array, boolean | null>();
/** Counts the clear pictures found, as each makes an earlier answer of gameKinds an old one. */
let learned = 0;
const listeners = new Set<() => void>();

/** Calls `fn` when a hull turned out to be see-through after gameKinds was asked: its picture had to be read first. Answers what stops it. */
export function onKindsLearned(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

/** The palette slots whose picture is known to be clear all over, a bit each. Those not read yet are read now. */
function clearSlots(d: api.Design): number {
  let bits = 0;
  api.slotSources(d).forEach((s, slot) => {
    const png = s.kind === 'image' ? d.palette[slot]?.image : null;
    if (!png?.length) return;
    const known = pictures.get(png);
    if (known) bits |= 1 << slot;
    else if (known === undefined) void readPicture(png);
  });
  return bits;
}

async function readPicture(png: Uint8Array): Promise<void> {
  // Nothing can be read outside a page, and a picture that stores no alpha is solid.
  if (!mayBeClear(png) || typeof createImageBitmap !== 'function' || typeof document === 'undefined') return void pictures.set(png, false);
  pictures.set(png, null);
  try {
    const img = await createImageBitmap(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });
    const c = document.createElement('canvas');
    [c.width, c.height] = [img.width, img.height];
    const g = c.getContext('2d', { willReadFrequently: true });
    g?.drawImage(img, 0, 0);
    const clear = g !== null && alphaKindOf(g.getImageData(0, 0, c.width, c.height).data) === 'clear';
    img.close();
    pictures.set(png, clear);
    if (!clear) return;
    learned++;
    for (const fn of [...listeners]) fn();
  } catch {
    // One that can't be read shows a texture of the library's in its place.
    pictures.set(png, false);
  }
}

/** Whether a PNG stores any alpha: its color type has a channel for it, or a tRNS chunk stands before its pixels. */
function mayBeClear(png: Uint8Array): boolean {
  if (png.length < 33) return false;
  if (png[25] === 4 || png[25] === 6) return true;
  const v = new DataView(png.buffer, png.byteOffset, png.byteLength);
  for (let at = 8; at + 8 <= png.length; at += 12 + v.getUint32(at)) {
    const name = String.fromCharCode(...png.subarray(at + 4, at + 8));
    if (name === 'tRNS') return true;
    if (name === 'IDAT') return false;
  }
  return false;
}

// ------------------------------------------------------------------ how they look

const LOOKS: Readonly<Record<HiddenKind, { readonly color: number; readonly dash: number }>> = Object.freeze({
  walked: { color: VIEW_COLOURS.game.walked, dash: 0 },
  path: { color: VIEW_COLOURS.game.path, dash: 0 },
  barrier: { color: VIEW_COLOURS.game.barrier, dash: 1 },
  hullVoid: { color: VIEW_COLOURS.game.hullVoid, dash: 0.5 },
  switch: { color: VIEW_COLOURS.game.switch, dash: 0 },
  seat: { color: VIEW_COLOURS.game.seat, dash: 0 },
  clearHull: { color: VIEW_COLOURS.game.clearHull, dash: 2 },
  volume: { color: VIEW_COLOURS.game.volume, dash: 0.25 },
});
/** How a kind is drawn over the ship: its color, and a line of its own so that color isn't all that tells them apart (`dash` in feet, 0 for an unbroken line). */
export function kindLook(k: HiddenKind): { readonly color: number; readonly dash: number } {
  return LOOKS[k];
}

// ------------------------------------------------------------------ drawing them

/** How strongly a space's faces are filled, and its edges, which show through the ship. */
const FILL = 0.12;
const EDGE = 0.65;
/** Edges between faces that meet at less than this (degrees) are inside a flat side. */
const EDGE_DEG = 1;
/** A path is a rod this thick, with a knob at each end, so that it can be clicked. In feet. */
const ROD_FT = 0.12;
const KNOB_FT = 0.35;
const SWITCH_PX = 7;
const FILL_ORDER = 2;
const LINE_ORDER = 5;
const noRaycast = (): void => undefined;

/** One kind's materials, made when the first of it is drawn. */
interface Dress {
  readonly fill: THREE.MeshBasicMaterial;
  readonly line: THREE.LineBasicMaterial | THREE.LineDashedMaterial;
}

/**
 * Draws the game's side while it shows: each part as faint faces and edges in its kind's color, a path as a rod, and the
 * switch points of the doors as dots. The faces hide behind the ship as any do, and the lines and paths show through it.
 * The scene has the faces (ShipScene.setGameDrawer), so clicks, outlines, moves and edit mode work on them as on any
 * part; the lines go along in the overlays. With the switch off and nothing peeked at it isn't the scene's drawer, and
 * nothing is built.
 */
export class GameSide implements GameDrawer {
  private readonly group = new THREE.Group();
  private readonly dresses = new Map<HiddenKind, Dress>();
  /** Each part's edges. */
  private readonly lines = new Map<number, THREE.LineSegments>();
  /** The paths among them, drawn over everything. */
  private readonly rods = new Set<number>();
  private switches: { readonly of: api.Design; readonly dots: THREE.Points } | null = null;
  private switchMat: THREE.PointsMaterial | null = null;
  private all = false;
  private some: ReadonlySet<number> = new Set();
  private wanted: { readonly of: api.Design; readonly kinds: ReadonlyMap<number, HiddenKind>; readonly ids: Set<number> } | null = null;

  constructor(private readonly scene: Pick<ShipScene, 'overlays' | 'clipPlanes' | 'setGameDrawer' | 'drawGame'>, private readonly companion: () => api.Companion) {
    this.group.name = 'game parts';
    this.group.userData.onClip = (planes: readonly THREE.Plane[]): void => this.clip(planes);
  }

  /** Draws them all, or those of `some` alone, on the design the scene has. */
  show(all: boolean, some: ReadonlySet<number>): void {
    this.all = all;
    this.some = some;
    this.wanted = null;
    if (!all && some.size === 0) {
      this.scene.setGameDrawer(null);
      this.dropSwitches();
      this.group.removeFromParent();
      return;
    }
    this.scene.overlays.add(this.group);
    this.scene.setGameDrawer(this);
    this.scene.drawGame();
  }

  /** The doors' switch points of `d`, those of the doors in `off` left out. */
  showSwitches(d: api.Design, off: ReadonlySet<number>): void {
    this.dropSwitches();
    if (!this.all) return;
    const at = partRows(d).flatMap((p) => (p.type === T.Door && !off.has(p.id) ? switchesOf(d, p.id) : []));
    if (!at.length) return;
    this.switchMat ??= this.clipped(new THREE.PointsMaterial({ color: LOOKS.switch.color, size: SWITCH_PX, sizeAttenuation: false, depthTest: false, transparent: true }));
    const dots = new THREE.Points(new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(at, 3)), this.switchMat);
    dots.name = 'switch points';
    dots.renderOrder = LINE_ORDER;
    dots.raycast = noRaycast;
    this.switches = { of: d, dots };
    this.group.add(dots);
  }

  // ---- the scene's calls

  wants(d: api.Design): ReadonlySet<number> {
    const kinds = gameKinds(d, this.companion());
    if (this.wanted?.of !== d || this.wanted.kinds !== kinds) {
      // The bare places of crew have an icon, which the scene draws as it is.
      const ids = new Set([...kinds].flatMap(([id, k]) => (k !== 'seat' && (this.all || this.some.has(id)) ? [id] : [])));
      this.wanted = { of: d, kinds, ids };
    }
    return this.wanted.ids;
  }

  draw(d: api.Design, id: number): GameDrawing | null {
    const kind = gameKinds(d, this.companion()).get(id);
    const made = kind === 'path' ? rodOf(d, id) : kind ? bodyOf(d, id) : null;
    if (!kind || !made) {
      // One with nothing to draw isn't asked for again.
      this.wanted?.ids.delete(id);
      return null;
    }
    const look = this.dress(kind);
    const lines = new THREE.LineSegments(made.edges, look.line);
    if (look.line instanceof THREE.LineDashedMaterial) lines.computeLineDistances();
    lines.name = `edges of part ${id}`;
    lines.matrixAutoUpdate = false;
    lines.renderOrder = LINE_ORDER;
    lines.raycast = noRaycast;
    this.lines.set(id, lines);
    if (kind === 'path') this.rods.add(id);
    this.group.add(lines);
    return { geometry: made.geometry, maps: made.maps, material: look.fill, thin: kind === 'path' };
  }

  follow(id: number, mesh: THREE.Mesh | null): void {
    const lines = this.lines.get(id);
    if (!lines) return;
    if (!mesh) {
      lines.removeFromParent();
      lines.geometry.dispose();
      this.lines.delete(id);
      this.rods.delete(id);
      return;
    }
    mesh.renderOrder = this.rods.has(id) ? LINE_ORDER : FILL_ORDER;
    lines.matrix.copy(mesh.matrix);
    lines.matrixWorldNeedsUpdate = true;
    lines.visible = mesh.visible;
  }

  // ---- materials

  private dress(k: HiddenKind): Dress {
    let x = this.dresses.get(k);
    if (!x) {
      const { color, dash } = LOOKS[k];
      const thin = k === 'path';
      const fill = this.clipped(
        new THREE.MeshBasicMaterial({
          color, side: THREE.DoubleSide, forceSinglePass: true, transparent: true, opacity: thin ? 0.9 : FILL, depthWrite: false, depthTest: !thin,
          ...(thin ? {} : { polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1 }),
        }),
      );
      const flat = { color, transparent: true, opacity: EDGE, depthTest: false, depthWrite: false };
      const line = this.clipped(dash ? new THREE.LineDashedMaterial({ ...flat, dashSize: dash, gapSize: dash * 0.6 }) : new THREE.LineBasicMaterial(flat));
      this.dresses.set(k, (x = { fill, line }));
    }
    return x;
  }
  private clipped<M extends THREE.Material>(m: M): M {
    const planes = this.scene.clipPlanes();
    m.clippingPlanes = planes.length ? [...planes] : null;
    return m;
  }
  private clip(planes: readonly THREE.Plane[]): void {
    for (const m of [...[...this.dresses.values()].flatMap((x) => [x.fill, x.line]), ...(this.switchMat ? [this.switchMat] : [])]) {
      m.clippingPlanes = planes.length ? [...planes] : null;
      m.needsUpdate = true;
    }
  }
  private dropSwitches(): void {
    this.switches?.dots.removeFromParent();
    this.switches?.dots.geometry.dispose();
    this.switches = null;
  }
}

interface Shape {
  readonly geometry: THREE.BufferGeometry;
  readonly edges: THREE.BufferGeometry;
  readonly maps: DrawnMaps;
}

function geometryOf(position: Float32Array): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.BufferAttribute(position, 3));
  // A group of material 0, as the scene's meshes have a list of materials.
  g.addGroup(0, position.length / 3, 0);
  g.computeBoundingBox();
  g.computeBoundingSphere();
  return g;
}

/** A space's, barrier's or hull's stored faces, each triangle (a, b, c) as (a, c, b), as the scene has every part's. */
function bodyOf(d: api.Design, id: number): Shape | null {
  const t = questions.topology({ design: d, companion: api.EMPTY_COMPANION }, id);
  if (!t?.triangles.length) return null;
  const n = t.triangles.length / 3;
  const position = new Float32Array(9 * n);
  const drawnToPoint = new Int32Array(3 * n);
  const drawnToFace = new Int32Array(n);
  const drawnToTri = new Int32Array(n);
  const faces = t.cornerStarts.length - 1;
  const triCounts = new Uint32Array(faces);
  for (let f = 0; f < faces; f++) {
    const from = t.cornerStarts[f]!;
    const to = t.cornerStarts[f + 1]!;
    triCounts[f] = to - from;
    for (let k = from; k < to; k++) {
      drawnToFace[k] = f;
      drawnToTri[k] = k - from;
      [0, 2, 1].forEach((c, i) => {
        const p = t.triangles[3 * k + c]!;
        drawnToPoint[3 * k + i] = p;
        position.set(t.points.subarray(3 * p, 3 * p + 3), 9 * k + 3 * i);
      });
    }
  }
  const geometry = geometryOf(position);
  return { geometry, edges: new THREE.EdgesGeometry(geometry, EDGE_DEG), maps: { drawnToPoint, drawnToFace, drawnToTri, triCounts } };
}

/** A path or ladder: a rod between its ends with a knob on each, and a line inside it for when the rod is too thin to see. */
function rodOf(d: api.Design, id: number): Shape | null {
  const ends = api.pathEnds(d, id);
  if (!ends || !ends.flat().every(Number.isFinite)) return null;
  const [a, b] = ends.map((e) => new THREE.Vector3(...e)) as [THREE.Vector3, THREE.Vector3];
  const at: number[] = [];
  const add = (g: THREE.BufferGeometry, m: THREE.Matrix4): void => {
    const flat = g.index ? g.toNonIndexed() : g;
    at.push(...(flat.applyMatrix4(m).getAttribute('position').array as Float32Array));
    flat.dispose();
    g.dispose();
  };
  const along = b.clone().sub(a);
  const length = along.length();
  if (length > 0) {
    const turn = new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 1, 0), along.divideScalar(length));
    add(new THREE.CylinderGeometry(ROD_FT, ROD_FT, length, 6, 1, true), new THREE.Matrix4().compose(a.clone().add(b).multiplyScalar(0.5), turn, new THREE.Vector3(1, 1, 1)));
  }
  for (const e of [a, b]) add(new THREE.OctahedronGeometry(KNOB_FT), new THREE.Matrix4().makeTranslation(e));
  const position = Float32Array.from(at);
  const corners = position.length / 3;
  const v = new THREE.Vector3();
  const drawnToPoint = Int32Array.from({ length: corners }, (_, i) => (v.fromArray(position, 3 * i).distanceToSquared(a) <= v.distanceToSquared(b) ? 0 : 1));
  const edges = new THREE.BufferGeometry().setFromPoints([a, b]);
  // A path has no faces: its triangles belong to none.
  return { geometry: geometryOf(position), edges, maps: { drawnToPoint, drawnToFace: new Int32Array(corners / 3).fill(-1), drawnToTri: new Int32Array(corners / 3), triCounts: new Uint32Array(0) } };
}

const doorSwitches = new WeakMap<object, readonly number[]>();
/** Where the game puts a door's switches, x, y and z in turn; by the door, which a step that leaves it alone keeps. */
function switchesOf(d: api.Design, id: number): readonly number[] {
  const door = api.getPart(d, id);
  let at = door ? doorSwitches.get(door) : undefined;
  if (!at) {
    at = api.doorInfo(d, id)?.switchesDrawn.flat() ?? [];
    if (door) doorSwitches.set(door, at);
  }
  return at;
}

// ------------------------------------------------------------------ the switch

/** Registers view.gameParts, which shows or hides them by the setting (the menu's checkbox goes through main), and has the view follow it. */
export function registerGameParts(r: ActionRegistry, c: GamePartsControl, view: { followGame(c: GamePartsControl): () => void }): () => void {
  const off = r.register('view.gameParts', { whileBusy: true, run: () => c.set(!c.shown()) });
  // Part numbers go with the game's parts. Before the view follows, so that what it redraws reads the new words.
  showPartNumbers(c.shown());
  const numbers = c.onChange(() => showPartNumbers(c.shown()));
  const stop = view.followGame(c);
  return () => (off(), numbers(), stop());
}
