// SPDX-License-Identifier: MIT
// The door marks (door builder plan, Task 13): while one door is selected, the view explains how it plays.
//
// - Its collision box, dashed in VIEW_COLOURS.doorBlock: the Closed mesh's outline grown by 2 ft (AuScDoor::
//   RefreshObstructionsCache, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11550-11559). It blocks a
//   player in every state but Open, Stuck Open and Locked Open, wherever the leaf is drawn (AuScDoor::IsPathBlocked,
//   OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11589-11612, with AuScDoorState::IsOpen,
//   OpenShoresMain@ae5f268 src/lib/data/designs/auscreporthelpers.cpp:121-124), and only outside the voids: a step
//   into a void meets no solid but barriers (AuScParts' step test, OpenShoresMain@ae5f268
//   src/lib/data/designs/auscparts.cpp:5049-5082).
// - The voids and walk paths tied to its Open state, the doorway's own (api.doorInfo's openVoids and openPaths), in
//   VIEW_COLOURS.doorHelper: voids as wire edges, paths as lines with a dot at each end. A path tied to another state
//   is no part of the open doorway and gets no mark. A void or path the view doesn't draw (hidden with the game's
//   flag, or outside local view) gets none either.
// - Its switches as 6 px dots where the game puts them (api.doorInfo's switchesDrawn), hollow where unset, each with
//   a faint circle of the game's 3 m switch reach on the door's floor around it: the game shows and works a switch
//   only within 3 m (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:4905, for buildings
//   OpenShoresMain@ae5f268 src/lib/atom/entities/structures/dabd.cpp:5585; CLEARANCES.switchReachFt), so the circle
//   shows whether the doorway's path comes within reach from each side. The game measures from where the player
//   stands, in 3D (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:4877), so the circle is the most
//   the reach can be on that floor.
//
// This is the one collision box the view draws: the state preview (ShipScene.setStatePreview) draws none of its own,
// and the marks show whenever a preview can. One per page (so one per tab), in the scene's overlays, so picking and the
// offscreen passes never meet it; clipped by the scene's planes (the floor view, the height cut, the clipping box) as
// the ship is. The box, voids and paths draw over the faces where they hide nothing (Wireframe, X-Ray), as the tool
// preview does; the switches and their reach draw over the faces in every mode, since an unset switch sits inside the
// leaf (both unset) or most often inside the hull (one unset, at the origin). The marks never touch the design:
// nothing here makes a step.
//
// Prior art: Hammer's helper drawing while an entity is selected, its bounding box and a door's move extent.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';
import { DEFAULT_DISPLAY, overlayDepthTest, type DisplayState } from '../../shared/display-state';
import { figuresOf, partRows } from './part-rows';
import { questions } from '../../shared/questions';

/** A switch dot's size on screen, in pixels. */
const SWITCH_PX = 6;
/** A path's end dots, the same size. */
const END_PX = 6;
/** The collision box's dashes, in feet. */
const DASH_FT = 0.5;
const GAP_FT = 0.3;
/** A void's wire edges: where its faces meet at more than this (degrees), so a flat side's diagonals don't show. */
const EDGE_DEG = 1;
/** Drawn after the ship and its other overlays; the switches and their reach last. */
const MARK_ORDER = 5;
const SWITCH_ORDER = 6;
/** The points on a reach circle. */
const REACH_SEGMENTS = 64;
/** How strongly a reach circle shows. */
const REACH_OPACITY = 0.45;

/** What the marks draw in: the page's ShipScene. */
export interface MarkScene {
  readonly overlays: THREE.Group;
  clipPlanes(): readonly THREE.Plane[];
  /** How the view draws now; Solid when left out. */
  readonly display?: DisplayState;
}

/** The twelve edges of box `b` as dashed lines drawn with `material`. */
function boxLines(b: api.DoorInfo['blocking'] & object, material: THREE.LineDashedMaterial): THREE.LineSegments {
  const [x0, y0, z0] = b.min;
  const [x1, y1, z1] = b.max;
  const c = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]];
  const edges = [0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 7, 7, 4, 0, 4, 1, 5, 2, 6, 3, 7];
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(edges.flatMap((i) => c[i]!), 3));
  const lines = new THREE.LineSegments(g, material);
  lines.computeLineDistances();
  return lines;
}

/** A round dot's alpha, `px` across: filled, or a ring for a hollow dot. Nearest filtering keeps its edge crisp at 6 px. */
export function dotTexture(hollow: boolean): THREE.DataTexture {
  const n = 16;
  const data = new Uint8Array(n * n * 4);
  const r = n / 2;
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const d = Math.hypot(x + 0.5 - r, y + 0.5 - r);
      const on = d <= r - 0.5 && (!hollow || d >= r - 4.5);
      data.set([255, 255, 255, on ? 255 : 0], (y * n + x) * 4);
    }
  }
  const t = new THREE.DataTexture(data, n, n);
  t.magFilter = THREE.NearestFilter;
  t.minFilter = THREE.NearestFilter;
  t.needsUpdate = true;
  return t;
}

function dotMaterial(color: number, map: THREE.Texture, px: number, hollow: boolean): THREE.PointsMaterial {
  const m = new THREE.PointsMaterial({ color, map, size: px, sizeAttenuation: false, alphaTest: 0.5, transparent: true });
  m.userData.hollow = hollow;
  return m;
}

function points(at: readonly (readonly number[])[], material: THREE.PointsMaterial): THREE.Points {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(at.flatMap((p) => [p[0]!, p[1]!, p[2]!]), 3));
  return new THREE.Points(g, material);
}

/** The door's floor: the lowest point of its Closed mesh, else the lowest switch less the switches' height above a floor. */
function doorFloor(d: api.Design, id: number, info: api.DoorInfo): number {
  const lo = figuresOf(d, [id], ['box'], { state: api.DOOR_STATES.Closed }).box?.min[2] ?? Infinity;
  return Number.isFinite(lo) ? lo : Math.min(...info.switchesDrawn.map((s) => s[2])) - api.CLEARANCES.switchHeightFt;
}

/** A circle of the switch reach's radius around `at`, level at height `z`. */
function reachCircle(at: readonly number[], z: number, material: THREE.LineBasicMaterial): THREE.LineLoop {
  const r = api.CLEARANCES.switchReachFt;
  const pos: number[] = [];
  for (let i = 0; i < REACH_SEGMENTS; i++) {
    const a = (i / REACH_SEGMENTS) * Math.PI * 2;
    pos.push(at[0]! + r * Math.cos(a), at[1]! + r * Math.sin(a), z);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  return new THREE.LineLoop(g, material);
}

export class DoorMarks {
  /** Named 'door marks'; its children 'blocking', 'void <id>', 'path <id>', 'switch 1', 'switch 2', 'reach 1' and 'reach 2'. */
  readonly group = new THREE.Group();
  private door: number | null = null;
  private readonly solid = dotTexture(false);
  private readonly ring = dotTexture(true);
  private readonly blockMat = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.doorBlock, dashSize: DASH_FT, gapSize: GAP_FT });
  private readonly helperMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.doorHelper });
  private readonly endMat = dotMaterial(VIEW_COLOURS.doorHelper, this.solid, END_PX, false);
  private readonly setMat = dotMaterial(VIEW_COLOURS.doorBlock, this.solid, SWITCH_PX, false);
  private readonly unsetMat = dotMaterial(VIEW_COLOURS.doorBlock, this.ring, SWITCH_PX, true);
  private readonly reachMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.doorBlock, transparent: true, opacity: REACH_OPACITY });
  /** What follows the display mode's depth test: the box, the voids and the paths. */
  private readonly depthMaterials: THREE.Material[] = [this.blockMat, this.helperMat, this.endMat];
  /** What draws over the faces in every mode: the switches and their reach. */
  private readonly topMaterials: THREE.Material[] = [this.setMat, this.unsetMat, this.reachMat];
  private readonly materials: THREE.Material[] = [...this.depthMaterials, ...this.topMaterials];

  /**
   * `undrawn` gives the parts the view doesn't draw (hidden, and outside local view: PartFlags.snapSkip), whose marks
   * are left out; by default the parts hidden with the game's flag.
   */
  constructor(
    private readonly scene: MarkScene,
    private readonly invalidate: () => void,
    private readonly undrawn: (d: api.Design) => ReadonlySet<number> = (d) => new Set(partRows(d).filter((p) => p.hidden).map((p) => p.id)),
  ) {
    for (const m of this.topMaterials) m.depthTest = false;
    this.group.name = 'door marks';
    // ShipScene tells its overlay groups of a display change and of new clip planes.
    this.group.userData.onDisplay = (s: DisplayState): void => this.setDepthTest(overlayDepthTest(s));
    this.group.userData.onClip = (planes: readonly THREE.Plane[]): void => this.setClip(planes);
  }

  /** The door whose marks are drawn, or null. */
  get id(): number | null {
    return this.door;
  }

  /** Draws door `id`'s marks from api.doorInfo(d, id), replacing any; null, or a part that isn't a door, takes them away. */
  show(d: api.Design | null, id: number | null): void {
    this.clear();
    const info = d !== null && id !== null ? api.doorInfo(d, id) : null;
    if (d !== null && id !== null && info) {
      this.door = id;
      this.draw(d, id, info);
      this.setClip(this.scene.clipPlanes());
      this.setDepthTest(overlayDepthTest(this.scene.display ?? DEFAULT_DISPLAY));
      this.scene.overlays.add(this.group);
    }
    this.invalidate();
  }

  dispose(): void {
    this.clear();
    for (const m of this.materials) m.dispose();
    this.solid.dispose();
    this.ring.dispose();
  }

  private draw(d: api.Design, id: number, info: api.DoorInfo): void {
    const add = (o: THREE.Object3D, name: string, order = MARK_ORDER): void => {
      o.name = name;
      o.traverse((c) => (c.renderOrder = order));
      this.group.add(o);
    };
    const off = this.undrawn(d);
    if (info.blocking) add(boxLines(info.blocking, this.blockMat), 'blocking');
    for (const v of info.openVoids) {
      if (off.has(v)) continue;
      const pos = questions.corners({ design: d, companion: api.EMPTY_COMPANION }, v);
      if (pos.length < 9) continue;
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
      const edges = new THREE.EdgesGeometry(g, EDGE_DEG);
      g.dispose();
      add(new THREE.LineSegments(edges, this.helperMat), `void ${v}`);
    }
    for (const p of info.openPaths) {
      if (off.has(p)) continue;
      const ends = api.pathEnds(d, p);
      if (!ends) continue;
      const path = new THREE.Group();
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.Float32BufferAttribute([...ends[0], ...ends[1]], 3));
      path.add(new THREE.Line(g, this.helperMat), points(ends, this.endMat));
      add(path, `path ${p}`);
    }
    const floor = doorFloor(d, id, info);
    info.switchesDrawn.forEach((at, k) => {
      add(points([at], info.switches[k] ? this.setMat : this.unsetMat), `switch ${k + 1}`, SWITCH_ORDER);
      add(reachCircle(at, floor, this.reachMat), `reach ${k + 1}`, SWITCH_ORDER);
    });
  }

  private clear(): void {
    this.door = null;
    this.group.removeFromParent();
    for (const c of [...this.group.children]) {
      c.removeFromParent();
      c.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
    }
  }

  /** Clips every mark by `planes`; three recompiles a material when its number of planes changes. */
  private setClip(planes: readonly THREE.Plane[]): void {
    for (const m of this.materials) {
      m.clippingPlanes = planes.length ? [...planes] : null;
      m.needsUpdate = true;
    }
  }

  /** Whether the box, voids and paths hide behind the ship's faces (Solid), or draw over everything (Wireframe, X-Ray). */
  private setDepthTest(on: boolean): void {
    for (const m of this.depthMaterials) {
      if (m.depthTest === on) continue;
      m.depthTest = on;
      m.needsUpdate = true;
    }
  }
}
