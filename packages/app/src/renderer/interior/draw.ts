// SPDX-License-Identifier: MIT
// What the drawing tools and handles of the Interior tab draw with: lines, dots and see-through faces over the ship, and a
// room's record as lines in the ship. Nothing here is picked by a click, and nothing asks the worker.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';
import { levelAt, levelSurface, type LevelSurface } from './level-surface';
import type { InteriorDeps, Px } from './deps';

/** The colors these drawings share, each for one meaning. */
export const INK = {
  /** What is being drawn or placed, and the picked rooms. */
  shape: VIEW_COLOURS.preview,
  /** What lights up under the pointer. */
  hot: VIEW_COLOURS.pointActive,
  /** Places to catch on, which are no handles. */
  gray: VIEW_COLOURS.part,
  /** Handles. */
  grip: VIEW_COLOURS.cursor,
  gripEdge: VIEW_COLOURS.cursorEdge,
  /** Bend handles on hallways and single-piece rooms (amber/gold diamond). */
  bend: VIEW_COLOURS.preview,
  /** Stretch handles at the ends of a picked wall (cyan/teal square). */
  stretch: VIEW_COLOURS.doorHelper,
  /** Something is wrong there. */
  wrong: VIEW_COLOURS.marker,
  quiet: VIEW_COLOURS.part,
} as const;

export interface Stroke {
  readonly points: readonly api.Vec3[];
  readonly color: number;
  readonly dashed?: boolean;
}
export interface Dot {
  readonly at: api.Vec3;
  readonly color: number;
}
const DASH_FT = 0.6;
const noPick = (): void => undefined;

/** Lines, dots and faces drawn over the ship in one group of the tab's overlay. Each set replaces the last of its kind. */
export class Sketchpad {
  private readonly group = new THREE.Group();
  private readonly solid: THREE.LineSegments;
  private readonly dashed: THREE.LineSegments;
  private readonly dotsAt: THREE.Points;
  private readonly dotsUnder: THREE.Points;
  private readonly faces: THREE.Mesh;

  constructor(private readonly d: InteriorDeps, name: string, o: { readonly dotPx?: number; /** The color of the faces; left out, the shape's. */ readonly fill?: number } = {}) {
    const over = { depthTest: false, depthWrite: false, transparent: true } as const;
    const px = o.dotPx ?? 9;
    this.group.name = name;
    this.solid = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ ...over, vertexColors: true }));
    this.dashed = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineDashedMaterial({ ...over, vertexColors: true, dashSize: DASH_FT, gapSize: DASH_FT * 0.7 }));
    this.dotsUnder = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial({ ...over, color: INK.gripEdge, size: px + 3, sizeAttenuation: false }));
    this.dotsAt = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial({ ...over, vertexColors: true, size: px, sizeAttenuation: false }));
    this.faces = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ color: o.fill ?? INK.shape, transparent: true, opacity: 0.18, depthWrite: false, side: THREE.DoubleSide, forceSinglePass: true }));
    [this.faces, this.solid, this.dashed, this.dotsUnder, this.dotsAt].forEach((m, i) => {
      m.renderOrder = 6 + i;
      m.frustumCulled = false;
      m.visible = false;
      m.raycast = noPick;
      this.group.add(m);
    });
    d.overlay.add(this.group);
  }

  lines(strokes: readonly Stroke[]): void {
    for (const [mesh, dashed] of [[this.solid, false], [this.dashed, true]] as const) {
      const at: number[] = [];
      const colors: number[] = [];
      for (const s of strokes) {
        if ((s.dashed ?? false) !== dashed) continue;
        const c = new THREE.Color(s.color);
        for (let i = 1; i < s.points.length; i++) {
          at.push(...s.points[i - 1]!, ...s.points[i]!);
          colors.push(c.r, c.g, c.b, c.r, c.g, c.b);
        }
      }
      this.fill(mesh, at, colors);
      if (dashed && at.length) this.dashed.computeLineDistances();
    }
  }
  dots(dots: readonly Dot[]): void {
    const at = dots.flatMap((x) => [...x.at]);
    this.fill(this.dotsUnder, at);
    this.fill(this.dotsAt, at, dots.flatMap((x) => new THREE.Color(x.color).toArray()));
  }
  /** Triangles, three corners each, see-through. */
  fillFaces(positions: Float32Array | null): void {
    this.fill(this.faces, positions ?? []);
  }
  clear(): void {
    this.lines([]);
    this.dots([]);
    this.fillFaces(null);
  }
  dispose(): void {
    this.group.removeFromParent();
    for (const m of [this.solid, this.dashed, this.dotsAt, this.dotsUnder, this.faces]) {
      m.geometry.dispose();
      (m.material as THREE.Material).dispose();
    }
    this.d.ctx.view.viewport.invalidate();
  }

  private fill(m: THREE.LineSegments | THREE.Points | THREE.Mesh, at: ArrayLike<number>, colors?: readonly number[]): void {
    if (!at.length && !m.visible) return;
    m.visible = at.length > 0;
    m.geometry.dispose();
    m.geometry = new THREE.BufferGeometry();
    m.geometry.setAttribute('position', new THREE.BufferAttribute(Float32Array.from(at), 3));
    if (colors) m.geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    this.d.ctx.view.viewport.invalidate();
  }
}

// ------------------------------------------------------------------ vectors and frames

export const dot = (a: readonly number[], b: readonly number[]): number => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!;
export const plus = (a: api.Vec3, b: api.Vec3, k = 1): api.Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
export const minus = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const size = (a: readonly number[]): number => Math.hypot(...a);
export const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
/** Column `c` of a frame: 0 to 2 its axes, 3 where it stands. */
export const column = (m: api.Mat4, c: 0 | 1 | 2 | 3): api.Vec3 => [m[c]!, m[4 + c]!, m[8 + c]!];
export const placed = (m: api.Mat4, p: api.Vec3): api.Vec3 => plus(plus(plus(column(m, 3), column(m, 0), p[0]), column(m, 1), p[1]), column(m, 2), p[2]);
/** `p` in frame `m`, which is a turn and a move. */
export const into = (m: api.Mat4, p: api.Vec3): api.Vec3 => {
  const r = minus(p, column(m, 3));
  return [dot(r, column(m, 0)), dot(r, column(m, 1)), dot(r, column(m, 2))];
};
export const times = (a: api.Mat4, b: api.Mat4): api.Mat4 => {
  const out: number[] = [];
  for (let r = 0; r < 4; r++) for (let c = 0; c < 4; c++) out.push(a[4 * r]! * b[c]! + a[4 * r + 1]! * b[4 + c]! + a[4 * r + 2]! * b[8 + c]! + a[4 * r + 3]! * b[12 + c]!);
  return out as unknown as api.Mat4;
};
/** The other way round of a turn and a move. */
export const undone = (m: api.Mat4): api.Mat4 => {
  const [x, y, z, o] = [column(m, 0), column(m, 1), column(m, 2), column(m, 3)];
  return [...x, -dot(x, o), ...y, -dot(y, o), ...z, -dot(z, o), 0, 0, 0, 1] as unknown as api.Mat4;
};
export const shifted = (by: api.Vec3): api.Mat4 => [1, 0, 0, by[0], 0, 1, 0, by[1], 0, 0, 1, by[2], 0, 0, 0, 1] as unknown as api.Mat4;
/** A turn of `deg` about the unit `axis` through `at`, anticlockwise seen from the axis's end. */
export const turnedAbout = (at: api.Vec3, axis: api.Vec3, deg: number): api.Mat4 => {
  const m = new THREE.Matrix4().makeRotationAxis(new THREE.Vector3(...axis), (deg * Math.PI) / 180);
  const e = m.elements;
  const turn = [e[0], e[4], e[8], 0, e[1], e[5], e[9], 0, e[2], e[6], e[10], 0, 0, 0, 0, 1] as unknown as api.Mat4;
  return times(times(shifted(at), turn), shifted([-at[0], -at[1], -at[2]]));
};
/** The plane a frame's x and y lie in, `over` feet up its z, as a surface: its (u, v) are the frame's x and y. */
export const frameSurface = (m: api.Mat4, over = 0): LevelSurface => levelSurface({ at: placed(m, [0, 0, over]), up: column(m, 2), x: column(m, 0) });

// ------------------------------------------------------------------ a room's shape as lines

export const heightOf = (s: api.Piece['floor'], [x, y]: api.Vec2): number => s.z + s.x * x + s.y * y;
export const isDome = (c: api.Piece['ceiling']): c is Extract<api.Piece['ceiling'], { rise: number }> => 'rise' in c;
/** A ceiling's height where the walls end. */
export const wallTop = (c: api.Piece['ceiling'], at: api.Vec2): number => (isDome(c) ? c.z : heightOf(c, at));

export function middleOf(corners: readonly api.Corner[]): api.Vec2 {
  const at = (i: 0 | 1): number => (Math.min(...corners.map((c) => c.at[i])) + Math.max(...corners.map((c) => c.at[i]))) / 2;
  return corners.length ? [at(0), at(1)] : [0, 0];
}

/** A piece's outline at its floor and its ceiling with a line up each corner, in the ship; a dome's ribs too. */
export function pieceLines(frame: api.Mat4, p: Pick<api.Piece, 'outline' | 'floor' | 'ceiling'>): api.Vec3[][] {
  if (p.outline.length < 2) return [];
  const flat = levelAt(0).trace(p.outline, true);
  const lift = (h: (at: api.Vec2) => number) => (q: api.Vec3): api.Vec3 => placed(frame, [q[0], q[1], h([q[0], q[1]])]);
  const floor = lift((at) => heightOf(p.floor, at));
  const top = lift((at) => wallTop(p.ceiling, at));
  const out = [flat.map(floor), flat.map(top), ...p.outline.map((c) => [floor([c.at[0], c.at[1], 0]), top([c.at[0], c.at[1], 0])])];
  const dome = p.ceiling;
  if (isDome(dome)) {
    const m = middleOf(p.outline);
    for (const c of p.outline) {
      out.push(Array.from({ length: 9 }, (_, i) => {
        const a = (i / 8) * (Math.PI / 2);
        return placed(frame, [m[0] + (c.at[0] - m[0]) * Math.cos(a), m[1] + (c.at[1] - m[1]) * Math.cos(a), dome.z + dome.rise * Math.sin(a)]);
      }));
    }
  }
  return out;
}

/** The pieces a record's space is drawn as; none for a model, the hull's inside or a corridor's path. */
export function piecesIn(s: api.Space | 'seen' | null | undefined): readonly api.Piece[] {
  return s && s !== 'seen' && (s.kind === 'pieces' || s.kind === 'fit') ? s.pieces : [];
}

/** A box's edges. */
export function boxLines(b: api.Box): api.Vec3[][] {
  const at = (i: number): api.Vec3 => [i & 1 ? b.max[0] : b.min[0], i & 2 ? b.max[1] : b.min[1], i & 4 ? b.max[2] : b.min[2]];
  return [0, 1, 2, 3, 4, 5, 6, 7].flatMap((i) => [1, 2, 4].filter((k) => !(i & k)).map((k) => [at(i), at(i | k)]));
}

export const pxBetween = (a: Px, b: Px): number => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** Where on the line through `at` along the unit `dir` the ray through `px` comes nearest, in feet from `at`; null when it looks along the line. */
export function alongRay(d: InteriorDeps, px: Px, at: api.Vec3, dir: api.Vec3): number | null {
  const ray = d.ctx.view.viewport.ray(px);
  const r: api.Vec3 = [ray.direction.x, ray.direction.y, ray.direction.z];
  const w = minus(at, [ray.origin.x, ray.origin.y, ray.origin.z]);
  const b = dot(dir, r);
  const under = 1 - b * b;
  return under < 1e-4 ? null : (b * dot(w, r) - dot(w, dir)) / under;
}

/** Where the pointer meets a level surface, from under it too, as a room is also taken by its ceiling from below. Null: nowhere, or seen edge on. */
export function meet(d: InteriorDeps, on: LevelSurface, px: Px): api.Vec2 | null {
  const ray = d.ctx.view.viewport.ray(px);
  const o: api.Vec3 = [ray.origin.x, ray.origin.y, ray.origin.z];
  const r: api.Vec3 = [ray.direction.x, ray.direction.y, ray.direction.z];
  const down = dot(r, on.up);
  const t = dot(minus(on.at, o), on.up) / down;
  // Seen edge on, a pixel is a mile.
  return Math.abs(down) > 0.02 && t > 0 ? on.toLevel(plus(o, r, t)).uv : null;
}

/** Shift's fine steps: the pointer counts a tenth while it is down, and goes on from there when it is let go. */
export class FinePointer {
  private raw: Px;
  private now: Px;
  constructor(from: Px) {
    this.raw = this.now = from;
  }
  at(px: Px, fine: boolean): Px {
    const k = fine ? 0.1 : 1;
    this.now = [this.now[0] + (px[0] - this.raw[0]) * k, this.now[1] + (px[1] - this.raw[1]) * k];
    this.raw = px;
    return this.now;
  }
}
