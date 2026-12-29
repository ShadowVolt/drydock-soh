// SPDX-License-Identifier: MIT
// Lightweight object-mode face/vertex drag handles for a selected Hull Interior RoomVoid.
// Commits a single undoable api.moveElements edit so downstream doors, hallways, and checks
// follow the edited walkable-space mesh live while Inner Walls stay independently Auto.
import * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { formatLength } from '../../units';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from '../deps';
import { EditDrag, type ActiveDrag, type GripSource } from '../drag';
import { alongRay, cross, dot, FinePointer, INK, meet, minus, plus, pxBetween, Sketchpad, size } from '../draw';
import { levelSurface } from '../level-surface';
import type { InteriorChange } from '../state';

export interface WalkedGrip {
  readonly kind: 'face' | 'vertex';
  readonly index: number;
  readonly position: api.Vec3;
  readonly normal: api.Vec3 | null;
}

const REACH_PX = 9;
const LEAST = 1e-4;

const gripKey = (g: WalkedGrip): string => `${g.kind}:${g.index}`;
const unit = (v: api.Vec3): api.Vec3 => plus([0, 0, 0], v, 1 / (size(v) || 1));

function isHullInteriorVoid(design: api.Design, companion: api.Companion, partId: number): boolean {
  const part = api.getPart(design, partId);
  if (!part || part.type !== api.PART_TYPES.RoomVoid) return false;
  const rooms = Object.values(companion.rooms?.rooms ?? {});
  return rooms.some((r) =>
    r.walked !== null && r.walked !== 'seen' && r.walked.kind === 'filled'
    && r.parts.some((p) => p.job === 'walked' && p.part === partId),
  );
}

function ownerRoomsOf(companion: api.Companion, partId: number): readonly RoomId[] {
  const out: RoomId[] = [];
  for (const [id, r] of Object.entries(companion.rooms?.rooms ?? {})) {
    if (r.parts.some((p) => p.job === 'walked' && p.part === partId)) out.push(id);
  }
  return out;
}

function translation(delta: api.Vec3): api.Mat4 {
  return [1, 0, 0, delta[0], 0, 1, 0, delta[1], 0, 0, 1, delta[2], 0, 0, 0, 1];
}

/** Computes face-center and unique vertex grips for a Hull Interior RoomVoid. */
export function walkedHandles(design: api.Design, companion: api.Companion, partId: number): readonly WalkedGrip[] {
  if (!isHullInteriorVoid(design, companion, partId)) return [];
  const faces = api.facesOf(design, partId);
  if (!faces.length) return [];

  const out: WalkedGrip[] = [];
  const seenVerts = new Set<string>();
  faces.forEach((f, fi) => {
    const pts: api.Vec3[] = [];
    for (const tri of f.tris) {
      for (const c of tri) {
        const p = c.pos;
        pts.push([p[0], p[1], p[2]]);
        const key = `${Math.round(p[0] * 1000)},${Math.round(p[1] * 1000)},${Math.round(p[2] * 1000)}`;
        if (!seenVerts.has(key)) {
          seenVerts.add(key);
          out.push({ kind: 'vertex', index: out.length, position: [p[0], p[1], p[2]], normal: null });
        }
      }
    }
    if (pts.length > 0) {
      const cx = pts.reduce((a, p) => a + p[0], 0) / pts.length;
      const cy = pts.reduce((a, p) => a + p[1], 0) / pts.length;
      const cz = pts.reduce((a, p) => a + p[2], 0) / pts.length;
      const n = f.tris[0]?.[0]?.normal ?? null;
      out.push({ kind: 'face', index: fi, position: [cx, cy, cz], normal: n ? [n[0], n[1], n[2]] : null });
    }
  });
  return out;
}

/** Builds a single undoable moveElements edit for dragging `grip` on `partId` by `delta`. */
export function walkedMoveEdit(partId: number, grip: WalkedGrip, delta: api.Vec3): api.Edit {
  const mat = translation(delta);
  if (grip.kind === 'face') {
    return api.moveElements(partId, { faces: [grip.index] }, mat);
  }
  return api.moveElements(partId, { points: [grip.position] }, mat);
}

/** Viewport drag handles for editing a selected Hull Interior RoomVoid in object mode. */
export class WalkedGrips implements GripSource, InteriorDrawing {
  readonly first = true;
  private readonly pad: Sketchpad;
  private readonly offs: (() => void)[];
  private grips: readonly WalkedGrip[] = [];
  private partId: number | null = null;
  private hot: string | null = null;
  private drag: ActiveDrag | null = null;

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'walked-grips');
    this.offs = [
      d.ctx.selection.onChange(() => this.draw()),
      d.ctx.view.edit.onChange(() => this.draw()),
    ];
    this.draw();
  }

  takes(px: Px): boolean {
    return this.gripAt(px) !== null;
  }

  over(px: Px): boolean {
    return this.gripAt(px) !== null;
  }

  hover(px: Px | null): void {
    const hot = px ? (this.gripAt(px) ? gripKey(this.gripAt(px)!) : null) : null;
    if (hot === this.hot) return;
    this.hot = hot;
    this.paint();
  }

  start(from: Px): ActiveDrag | null {
    const grip = this.gripAt(from);
    const partId = this.partId;
    if (!grip || partId === null) return null;
    const { d } = this;
    const follow = this.follow(grip, from);
    if (!follow) return null;

    const rooms = ownerRoomsOf(d.host().companion, partId);
    const t = TEXT.interior.drag;
    const label = TEXT.interior.roomPart.editWalkableSpace;
    const drag = new EditDrag<api.Vec3>(d, {
      rooms,
      label: () => label,
      edits: (delta) => (size(delta) < LEAST ? null : [walkedMoveEdit(partId, grip, delta)]),
      typedAs: 'length',
      says: (delta) => `${t.move(formatLength(size(delta), d.ctx.units()))}. ${t.typeIt}`,
      ended: () => {
        this.drag = null;
        this.draw();
      },
    });
    const fine = new FinePointer(from);
    this.hot = gripKey(grip);
    return (this.drag = {
      move: (px, mods) => {
        const delta = drag.live ? follow(fine.at(px, mods.shift), mods) : null;
        if (delta) drag.to(delta);
      },
      key: (e) => drag.key(e),
      release: () => void drag.release(),
      cancel: () => drag.cancel(),
    });
  }

  update(_what?: ReadonlySet<InteriorChange>): void {
    this.draw();
  }

  dispose(): void {
    this.drag?.cancel();
    for (const off of this.offs.splice(0)) off();
    this.pad.dispose();
  }

  private activePart(): number | null {
    if (this.d.ctx.view.edit.on || this.d.state.tool !== null) return null;
    const { ids } = this.d.ctx.selection;
    if (ids.length !== 1) return null;
    const partId = ids[0]!;
    const { design, companion } = this.d.host();
    return isHullInteriorVoid(design, companion, partId) ? partId : null;
  }

  private gripAt(px: Px): WalkedGrip | null {
    if (this.drag || !this.grips.length || this.partId === null) return null;
    const v = this.d.ctx.view.viewport;
    let best: { g: WalkedGrip; far: number } | null = null;
    for (const g of this.grips) {
      if (!v.inFront(g.position)) continue;
      const far = pxBetween(px, v.project(g.position));
      if (far <= REACH_PX && (!best || far < best.far)) best = { g, far };
    }
    return best?.g ?? null;
  }

  private follow(grip: WalkedGrip, from: Px): ((px: Px, mods: Mods) => api.Vec3 | null) | null {
    const { d } = this;
    if (grip.kind === 'face' && grip.normal && size(grip.normal) > 0.5) {
      const dir = unit(grip.normal);
      const t0 = alongRay(d, from, grip.position, dir);
      if (t0 !== null) {
        return (px) => {
          const t = alongRay(d, px, grip.position, dir);
          return t === null ? null : plus([0, 0, 0], dir, t - t0);
        };
      }
    }
    const ray = d.ctx.view.viewport.ray(from);
    const camFwd = unit([ray.direction.x, ray.direction.y, ray.direction.z]);
    const refUp: api.Vec3 = Math.abs(dot(camFwd, [0, 0, 1])) > 0.9 ? [1, 0, 0] : [0, 0, 1];
    const camRight = unit(cross(camFwd, refUp));
    const plane = levelSurface({ at: grip.position, up: camFwd, x: camRight });
    const uv0 = meet(d, plane, from);
    if (!uv0) return null;
    const p0 = plane.frameAt(uv0);
    const start: api.Vec3 = [p0[3]!, p0[7]!, p0[11]!];
    return (px) => {
      const uv = meet(d, plane, px);
      if (!uv) return null;
      const p = plane.frameAt(uv);
      return minus([p[3]!, p[7]!, p[11]!], start);
    };
  }

  private draw(): void {
    const partId = this.activePart();
    this.partId = partId;
    if (partId === null) {
      this.grips = [];
      this.hot = null;
      this.pad.clear();
      return;
    }
    const { design, companion } = this.d.host();
    this.grips = walkedHandles(design, companion, partId);
    this.paint();
  }

  private paint(): void {
    if (!this.grips.length) {
      this.pad.dots([]);
      return;
    }
    this.pad.dots(this.grips.map((g) => ({
      at: g.position,
      color: gripKey(g) === this.hot ? INK.hot : g.kind === 'face' ? INK.grip : INK.stretch,
    })));
  }
}
