// SPDX-License-Identifier: MIT
// The ship as the floor shown has it: everything above a height over it cut away by a clipping plane, which all in the view follows, edit
// mode and Claude's render_view too. The state owns which floor it is (InteriorState.floor); this only draws it, with a grid on it. The Floor
// View of the other tabs (view/cut-view.ts) is off while the tab shows, and comes back as it was.
// It is cut along the up of the picked room: a tilted room has a surface of its own, and one whose down turns, as a cylinder's and a ball's, isn't cut at
// all, since there is no above in it (look/near-walls.ts sees to it that one looks in). What the cut leaves out besides is there as well.
// While the camera stands or walks in the ship nothing is cut, and the grid is away: a person there sees the room round them, ceiling and all.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { FLOOR_CUT_LIMITS_FT } from '../../shared/ipc';
import { PITCH_LIMIT } from '../view/camera-math';
import { CUT_HAIR_FT, floorName, pageCut, topOver, type FloorStandIn } from '../view/cut-view';
import { downOf, floorOf, type RoomDown } from '../view/room-down';
import { VIEW_COLOURS } from '../theme';
import { unbarred } from './hands/rooms-place';
import type { InteriorDeps, InteriorDrawing } from './deps';
import { levelAt, levelSurface, type LevelSurface } from './level-surface';
import { stepIn } from './look/scale';
import { anyAcross, col, dot, squareTo } from '../../shared/joint-math';
import { SAME_FLOOR_FT, type InteriorChange } from './state';

/** How far past the ship the grid is drawn. */
const MARGIN_FT = 3;
/** In an empty ship: this far each way. */
const EMPTY_FT = 30;
/** The grid stands this far over the floor, so the floor doesn't flicker through it. */
const LIFT_FT = 0.04;
/** The most grid lines one way; the spacing doubles until they fit. */
const MOST_LINES = 60;

export class FloorCut implements InteriorDrawing {
  /** A leaning room's own floor in place of a level one (viewFromFloor). */
  private leaning: { readonly room: RoomId; readonly surface: LevelSurface } | null = null;
  private now: LevelSurface | null = null;
  /** How high over the floor of `now` it can be cut. */
  private top = 0;
  private standing = false;
  /** The picked room is cut at this share of its height, as the strip was set; null: over its walls, so that all of them can be taken hold of. */
  private share: number | null = null;
  private holding = false;
  private asked = 0;
  private readonly gridMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.floorGrid, transparent: true, opacity: 0.16, depthWrite: false });
  private readonly lines = new THREE.Group();
  private readonly standIn: FloorStandIn;
  /** The grid's spacing as it is drawn: it goes along with how much of the ship is in the view. */
  private gridBy = 0;
  private readonly offDraw: () => void;

  constructor(private readonly d: InteriorDeps) {
    this.lines.name = 'floor shown';
    d.overlay.add(this.lines);
    this.standIn = {
      name: () => this.name(),
      planes: () => this.plane(),
      topFt: () => (this.now ? Math.max(this.top, this.roomHigh() ?? 0) : null),
      aboveFt: () => (this.roomHigh() === null ? null : this.above()),
      setAbove: (ft) => {
        const high = this.roomHigh();
        if (high === null) return false;
        // Set at its top or over it, it is over the walls again however high they get.
        this.share = ft === null || ft >= high ? null : ft / high;
        return true;
      },
      stood: (on) => {
        this.standing = on;
        this.lines.visible = !on;
      },
    };
    pageCut()?.standIn(this.standIn);
    // What is pulled may grow past the cut: the room is whole until it is let go.
    const offHeld = d.held.onChange(() => {
      if (d.held.holding === this.holding) return;
      this.holding = d.held.holding;
      pageCut()?.redraw();
      d.ctx.view.viewport.invalidate();
    });
    const offDraw = d.ctx.view.onDraw(() => {
      if (this.now && this.gridStep(this.now) !== this.gridBy) this.draw();
    });
    this.offDraw = () => (offHeld(), offDraw());
  }

  /** The surface of the floor shown: what tools draw and land on. Null with none shown. */
  get surface(): LevelSurface | null {
    return this.now;
  }

  /** Squares the camera to the floor of `room`, and the cut to it. */
  async viewFromFloor(room: RoomId): Promise<void> {
    const { state, ctx } = this.d;
    const row = state.row(room);
    if (!row) return;
    const mine = ++this.asked;
    const a = await this.d.host().interior<'room'>({ kind: 'room', room: roomRefOf(room) });
    if (mine !== this.asked) return;
    if (!a.ok) {
      if ('refused' in a) ctx.status(a.refused, 'problem');
      return;
    }
    const m = a.found.frame;
    if (state.activeRoom !== room || !this.leanTo(room)) state.showFloor(row.floorFt);
    ctx.view.viewport.frameSelected(row.contents.length ? unbarred(this.d.host().design, row.contents) : row.parts);
    this.aim(col(m, 2));
  }

  update(what: ReadonlySet<InteriorChange>): void {
    const { state } = this.d;
    const room = state.activeRoom;
    // A room just picked: its own floor, or none of any.
    if (what.has('rooms')) {
      const { kind } = this.down();
      if (kind === 'leans' && this.leaning?.room !== room && this.leanTo(room!)) return;
      if (kind === 'turns' && state.row(room!)!.floorFt === null && state.floor !== null) return state.showFloor(null);
    }
    const had = this.leaning;
    if (had && ((state.floor !== null && !this.onOwn()) || had.room !== room)) this.leaning = null;
    // It was moved or turned.
    else if (had && what.has('view')) {
      const surface = this.floorUnder(had.room);
      this.leaning = surface && { room: had.room, surface };
    }
    if (what.has('floor') || what.has('view') || what.has('rooms') || had !== this.leaning) {
      this.place();
      if (what.has('floor')) this.turnOver();
    }
  }

  dispose(): void {
    this.asked++;
    this.offDraw();
    this.now = null;
    pageCut()?.standIn(null);
    empty(this.lines);
    this.lines.removeFromParent();
    this.gridMat.dispose();
  }

  /** Whether all of `ids` stand over the cut, so that nothing of them shows. */
  hides(ids: readonly number[]): boolean {
    const s = this.now;
    const box = s && !this.standing && ids.length ? this.d.ctx.view.scene.boxOf(ids) : null;
    return box !== null && corners(box).every((p) => s!.toLevel(p).over > this.above());
  }

  // ------------------------------------------------------------------ the picked room's own floor

  /** How down goes in the picked room; the ship's way with none picked. */
  private down(): RoomDown {
    const { state } = this.d;
    const row = state.activeRoom === null ? null : state.row(state.activeRoom);
    return row ? downOf(this.d.host().design, row.parts) : { kind: 'ship', up: [0, 0, 1] };
  }
  /** Cuts along the floor of a room that leans; false for one that doesn't. */
  private leanTo(room: RoomId): boolean {
    const surface = this.floorUnder(room);
    if (!surface) return false;
    // First, so that what hears of the floor finds the surface.
    this.leaning = { room, surface };
    if (this.d.state.floor !== null && !this.onOwn()) this.d.state.showFloor(null);
    else {
      this.place();
      this.turnOver();
    }
    return true;
  }
  /** The plane of the lowest floor of a room that leans, square to its own up; null for any other. */
  private floorUnder(room: RoomId): LevelSurface | null {
    const { design, companion } = this.d.host();
    const row = this.d.state.row(room);
    const down = row && downOf(design, row.parts);
    if (!row || down?.kind !== 'leans') return null;
    const { up } = down;
    let at: api.Vec3 | null = null;
    for (const id of row.parts) for (const t of floorOf(design, id)) for (const p of t) if (!at || dot(p, up) < dot(at, up)) at = p;
    const frame = row.key === null ? null : companion.rooms?.rooms[row.key]?.frame;
    return at && levelSurface({ at, up, x: (frame && squareTo(col(frame, 0), up)) ?? anyAcross(up) });
  }
  /** Whether the floor shown is that of a picked room whose down turns: there is no one way to cut it, so the ship stays whole. */
  private uncut(): boolean {
    return this.onOwn() && this.down().kind === 'turns';
  }
  /** Whether the floor shown is the picked room's own, and not one that was gone to since. */
  private onOwn(): boolean {
    const { state } = this.d;
    const own = state.activeRoom === null ? null : (state.row(state.activeRoom)?.floorFt ?? null);
    return own !== null && state.floor !== null && Math.abs(own - state.floor) <= SAME_FLOOR_FT;
  }

  // ------------------------------------------------------------------ the cut

  /** The camera sees the floor: one that looks at its underside is turned over, straight across it. */
  private turnOver(): void {
    if (!this.now) return;
    const t = this.d.ctx.view.viewport.basis().toward;
    const { up } = this.now;
    const k = t[0] * up[0] + t[1] * up[1] + t[2] * up[2];
    if (k < 0) this.aim([t[0] - 2 * k * up[0], t[1] - 2 * k * up[1], t[2] - 2 * k * up[2]]);
  }
  private aim(toward: api.Vec3): void {
    const { view } = this.d.ctx;
    const level = Math.hypot(toward[0], toward[1]);
    const pitch = Math.max(-PITCH_LIMIT, Math.min(PITCH_LIMIT, Math.atan2(toward[2], level)));
    view.viewport.orbit = { ...view.viewport.orbit, pitch, ...(level > 1e-3 ? { yaw: Math.atan2(toward[0], toward[1]) } : {}) };
    view.cameraMoved(false);
  }

  private name(): string | null {
    if (!this.now || this.standing) return null;
    const { state } = this.d;
    if (this.leaning) return state.row(this.leaning.room)?.name ?? null;
    return floorName(state.floorRow, state.floor ?? 0, this.d.ctx.units());
  }
  /** three keeps the side a plane's normal points to: what is under the cut. */
  private plane(): THREE.Plane[] {
    if (!this.now) return [];
    const n = new THREE.Vector3(...this.now.up);
    return [new THREE.Plane(n.clone().negate(), n.dot(new THREE.Vector3(...this.now.at)) + this.above())];
  }
  /** How high the picked room is over the floor shown, when that is its own; null for any other floor. */
  private roomHigh(): number | null {
    const { state, ctx } = this.d;
    const row = state.activeRoom === null ? null : state.row(state.activeRoom);
    if (!this.now || !row || !(this.leaning?.room === row.id || this.onOwn())) return null;
    const box = ctx.view.scene.boxOf(row.own);
    const high = box ? topOver(box, (p) => this.now!.toLevel(p).over) : 0;
    return high > FLOOR_CUT_LIMITS_FT[0] ? high : null;
  }
  /** How high over its floor the ship is cut: at the picked room's top, or as far up it as the strip was set; with none picked the height for every floor, held to this one's top. */
  private above(): number {
    const high = this.roomHigh();
    if (high !== null) return this.holding ? Math.max(high, this.top) : high * (this.share ?? 1);
    return pageCut()?.aboveFor(this.top) ?? api.FLOOR_CUT_ABOVE_FT;
  }
  /** The most it can be cut at: the next floor there is; over the top one the ship's highest place. */
  private topOf(s: LevelSurface): number {
    const [least] = FLOOR_CUT_LIMITS_FT;
    const next = this.leaning ? undefined : this.d.state.floors.find((f) => f.z - s.at[2] > least);
    if (next) return next.z - s.at[2] - CUT_HAIR_FT;
    const { scene } = this.d.ctx.view;
    const box = scene.boxOf(scene.ids());
    return Math.max(least, box ? topOver(box, (p) => s.toLevel(p).over) : EMPTY_FT);
  }

  /** The surface as it is now, and all that is drawn by it. */
  private place(): void {
    const z = this.d.state.floor;
    this.now = this.leaning?.surface ?? (z === null || this.uncut() ? null : levelAt(z));
    this.top = this.now ? this.topOf(this.now) : 0;
    this.draw();
    pageCut()?.redraw();
    this.d.ctx.view.viewport.invalidate();
  }

  /** A line of the grid for each step that can be told apart in the view, never nearer than the user's grid. */
  private gridStep(s: LevelSurface): number {
    const { ctx } = this.d;
    return Math.max(ctx.gridSnap().gridFt, stepIn(ctx.view.viewport.feetPerPixelAt(s.at), ctx.units()));
  }

  /** The grid, round the ship on the floor shown. */
  private draw(): void {
    empty(this.lines);
    const s = this.now;
    if (!s) return;
    const box = this.d.ctx.view.scene.frameBox();
    const at = box ? corners(box).map((p) => s.toLevel(p).uv) : [];
    const reach = (i: 0 | 1): api.Vec2 => (at.length ? [Math.min(...at.map((q) => q[i])) - MARGIN_FT, Math.max(...at.map((q) => q[i])) + MARGIN_FT] : [-EMPTY_FT, EMPTY_FT]);
    const both = [reach(0), reach(1)] as const;
    this.gridBy = this.gridStep(s);
    const out: number[] = [];
    for (const i of [0, 1] as const) {
      const [lo, hi] = both[i];
      const [a, b] = both[i === 0 ? 1 : 0];
      let by = this.gridBy;
      while ((hi - lo) / by > MOST_LINES) by *= 2;
      for (let x = Math.ceil(lo / by) * by; x <= hi + 1e-9; x += by) for (const y of [a, b]) out.push(...s.toShip(i === 0 ? [x, y] : [y, x], LIFT_FT));
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(out, 3));
    const grid = new THREE.LineSegments(g, this.gridMat);
    grid.renderOrder = 1;
    grid.raycast = () => undefined;
    this.lines.add(grid);
  }
}

const corners = (b: { readonly min: api.Vec3; readonly max: api.Vec3 }): api.Vec3[] =>
  Array.from({ length: 8 }, (_, i): api.Vec3 => [i & 1 ? b.max[0] : b.min[0], i & 2 ? b.max[1] : b.min[1], i & 4 ? b.max[2] : b.min[2]]);
function empty(g: THREE.Group): void {
  for (const c of g.children) (c as THREE.LineSegments).geometry.dispose();
  g.clear();
}
