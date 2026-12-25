// SPDX-License-Identifier: MIT
// A room with no walls to see, as a walkway on top of the hull, drawn by the space where people can be: its far sides filled faintly and its
// edges dashed, so that it is told from a wall. The space of any room is drawn the same way while it is what is picked of it.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { RoomListRow } from '../../../shared/interior-protocol';
import { cross, sub, unit } from '../../../shared/joint-math';
import { VIEW_COLOURS } from '../../theme';
import { shellOf } from '../../view/room-down';
import type { InteriorDeps, InteriorDrawing } from '../deps';
import type { InteriorChange } from '../state';

const FILL = 0.16;
const EDGE = 0.8;
const DASH_FT = 0.8;
/** Faces that meet at less than this are one side, in degrees. */
const EDGE_DEG = 20;
const noPick = (): void => undefined;

/** Whether nothing of a kept room is seen: no plain surface, and no model in their place. */
export function isBare(r: api.RoomRecord): boolean {
  return r.walked !== null && (r.seen.kind === 'pieces' || r.seen.kind === 'run') && Object.values(r.surfaces).every((s) => s === 'none');
}

export class BareRooms implements InteriorDrawing {
  private readonly group = new THREE.Group();
  /** Seen from inside alone, as walls are: the near sides are open. */
  private readonly fill = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.game.walked, side: THREE.FrontSide, transparent: true, opacity: FILL, depthWrite: false });
  private readonly line = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.game.walked, transparent: true, opacity: EDGE, dashSize: DASH_FT, gapSize: DASH_FT * 0.6 });
  private readonly offs: (() => void)[];
  /** The parts drawn, each by the part it was drawn from: only what a step changed is made anew. */
  private readonly drawn = new Map<number, { readonly of: object; readonly things: readonly (THREE.Mesh | THREE.LineSegments)[] }>();

  constructor(private readonly d: InteriorDeps) {
    this.group.name = 'rooms without walls';
    d.overlay.add(this.group);
    this.offs = [
      d.previews.onShown(() => this.follow()),
      d.ctx.moves.onStanding(() => this.follow()),
      d.ctx.view.onDraw(() => this.clip()),
    ];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('view') || what.has('space') || what.has('rooms') || what.has('game')) this.draw();
    this.follow();
  }
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    for (const id of [...this.drawn.keys()]) this.drop(id);
    this.fill.dispose();
    this.line.dispose();
    this.group.removeFromParent();
  }

  private draw(): void {
    const { state } = this.d;
    const { design, companion } = this.d.host();
    const shown = (r: RoomListRow): boolean => {
      const record = r.key === null ? undefined : companion.rooms?.rooms[r.key];
      return (record !== undefined && isBare(record)) || (state.space === 'walked' && r.id === state.activeRoom);
    };
    // While the game's parts show, these are drawn already.
    const wanted = new Set(state.gameParts ? [] : (state.view?.rooms ?? []).filter(shown).flatMap((r) => r.parts));
    for (const [id, { of }] of [...this.drawn]) if (!wanted.has(id) || api.getPart(design, id) !== of) this.drop(id);
    for (const id of wanted) {
      const part = this.drawn.has(id) ? null : api.getPart(design, id);
      const shell = part && shellOf(design, id);
      if (!part || !shell) continue;
      const faces = new THREE.BufferGeometry();
      // Their fronts to the room.
      faces.setAttribute('position', new THREE.Float32BufferAttribute(shell.flatMap(([a, b, c]) => [...a, ...c, ...b]), 3));
      const mesh = new THREE.Mesh(faces, this.fill);
      const lines = new THREE.LineSegments(new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(edgesOf(shell), 3)), this.line);
      lines.computeLineDistances();
      mesh.renderOrder = 2;
      lines.renderOrder = 5;
      for (const x of [mesh, lines]) {
        x.name = `walked space ${id}`;
        x.raycast = noPick;
        this.group.add(x);
      }
      this.drawn.set(id, { of: part, things: [mesh, lines] });
    }
    this.d.ctx.view.viewport.invalidate();
  }
  /** What a preview draws in its own way, or takes away, isn't drawn here meanwhile; nor is any of it for somebody who stands in the ship. */
  private follow(): void {
    this.group.visible = this.d.ctx.moves.standingEye === null;
    const now = this.d.previews.now;
    const gone = new Set(now ? [...now.parts.map((p) => p.id), ...now.removed] : []);
    for (const [id, { things }] of this.drawn) for (const x of things) x.visible = !gone.has(id);
  }
  private clip(): void {
    const planes = this.d.ctx.view.scene.clipPlanes();
    for (const m of [this.fill, this.line]) {
      if ((m.clippingPlanes?.length ?? 0) !== planes.length) m.needsUpdate = true;
      m.clippingPlanes = planes.length ? [...planes] : null;
    }
  }
  private drop(id: number): void {
    for (const x of this.drawn.get(id)?.things ?? []) {
      x.removeFromParent();
      x.geometry.dispose();
    }
    this.drawn.delete(id);
  }
}

type Tri = readonly [api.Vec3, api.Vec3, api.Vec3];
/** The edges between the sides of a shell, end to end. */
function edgesOf(shell: readonly Tri[]): number[] {
  const g = new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(shell.filter(([a, b, c]) => unit(cross(sub(b, a), sub(c, a)))).flat(2), 3));
  const e = new THREE.EdgesGeometry(g, EDGE_DEG);
  const out = Array.from(e.getAttribute('position').array);
  g.dispose();
  e.dispose();
  return out;
}
