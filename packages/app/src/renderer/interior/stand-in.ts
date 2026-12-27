// SPDX-License-Identifier: MIT
// Standing in a room (Stand Here, on a room's card and at the end of its row): the camera at eye height on its floor, which walks up to the walls and
// through doors, with a line over the view that says where one is and leads back. Esc and Back give the view from before again.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../shared/interior-protocol';
import { FEET_PER_METER } from '../../shared/grid-snap';
import { withKeys } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { takeKeys } from '../frame/page-parts';
import { el, setText } from '../systems/dom';
import { inField } from '../typing';
import { downOf, floorOf, middleOfFloor, placeOverFeet, upIn, walkedAt, walkedBounds } from '../view/room-down';
import type { WalkBounds } from '../view/walk';
import type { InteriorDeps, InteriorDrawing } from './deps';
import { Joints } from './joint-record';
import { sizesIn } from './openings';
import { sessionNow } from './session';
import type { InteriorChange } from './state';
import { BODY_FT, longWay, middleOf, planRooms, roomBounds, roomUnder, type PlanRoom } from './walk-bounds';

/** People stand upright under this much. */
const UPRIGHT_FT = 2 * FEET_PER_METER;

/** Stands in a room at its middle, looking along its longer side. */
export function standInRoom(d: InteriorDeps, room: RoomId): void {
  const { ctx, state } = d;
  const row = state.row(room);
  const down = row && downOf(d.host().design, row.parts);
  // Where down leans or turns there is no plan to go by: the walked space itself says where one can be, and what is up there.
  if (row && (down?.kind === 'leans' || down?.kind === 'turns')) return standOnFloor(d, row.parts);
  const r = planRooms(state.view).find((x) => x.id === room);
  if (!r) return ctx.status(TEXT.camera.nothingThere, 'note');
  // The rooms as they are at each step: a wall may move while one stands, and a door be made.
  let made: { readonly view: typeof state.view; readonly links: Joints['all']; readonly bounds: WalkBounds } | null = null;
  const bounds: WalkBounds = {
    step(from, to) {
      const { view } = state;
      const links = Joints.now(d);
      if (made?.view !== view || made.links !== links) made = { view, links, bounds: roomBounds(planRooms(view), links ?? [], BODY_FT, sizesIn(d.host().companion.rooms?.links)) };
      return made.bounds.step(from, to);
    },
  };
  const [x, y] = middleOf(r);
  const place: api.Vec3 = [x, y, r.floorZ];
  const way = longWay(r);
  // As near to the place as the walls let one stand.
  ctx.moves.standIn(bounds.step(place, place), [way[0], way[1], 0], bounds);
}

/** Stands on the floor of these walked parts that is nearest to what the view looks at, looking the way the view does. */
function standOnFloor(d: InteriorDeps, parts: readonly number[]): void {
  const { ctx } = d;
  const { design } = d.host();
  const { orbit } = ctx.view.viewport;
  let best: { readonly at: api.Vec3; readonly up: api.Vec3; readonly far: number } | null = null;
  for (const id of parts) {
    const up = upIn(design, id);
    const at = up && middleOfFloor(floorOf(design, id));
    if (!at) continue;
    const far = Math.hypot(at[0] - orbit.target[0], at[1] - orbit.target[1], at[2] - orbit.target[2]);
    if (!best || far < best.far) best = { at, up, far };
  }
  if (!best) return ctx.status(TEXT.camera.nothingThere, 'note');
  const t = ctx.view.viewport.basis().toward;
  ctx.moves.standIn(best.at, [-t[0], -t[1], -t[2]], walkedBounds(() => d.host().design, best.up));
}

/** The line over the view while one stands in a room, and the walk's keys. */
export class StandIn implements InteriorDrawing {
  private readonly chip = el('div', 'only-chip');
  private readonly words = el('span');
  private readonly offs: (() => void)[] = [];

  constructor(private readonly d: InteriorDeps) {
    const { moves, view } = d.ctx;
    const back = el('button', '', TEXT.interior.stand.back);
    back.type = 'button';
    back.addEventListener('mousedown', (e) => e.preventDefault());
    back.addEventListener('click', () => moves.stepOut());
    this.chip.append(this.words, back);
    view.element.append(this.chip);
    this.offs.push(moves.onStanding(() => this.stood()), takeKeys({ key: (e) => this.key(e), keyUp: (e) => moves.standKeyUp(e) }));
    this.stood();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (!what.has('view')) return;
    // Rooms are others, by an undo say: one goes on standing where there still is a room, else steps out.
    const { moves } = this.d.ctx;
    const eye = moves.standsIn && this.d.state.view ? moves.standingEye : null;
    if (eye && !this.roomRound(eye)) moves.stepOut();
    this.stood();
  }
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.d.ctx.moves.stepOut();
    this.chip.remove();
  }

  private stood(): void {
    const { moves, keymap } = this.d.ctx;
    const eye = moves.standingEye;
    const room = moves.standsIn && eye ? this.roomRound(eye) : null;
    if (room) setText(this.words, withKeys(TEXT.interior.stand.inRoom(room.name), keymap()));
    this.chip.hidden = !moves.standsIn;
  }
  /** The walk's keys and Esc, after a drag that runs and what is typed. */
  private key(e: KeyboardEvent): boolean {
    const { moves, view } = this.d.ctx;
    if (!moves.standsIn || view.edit.on || (sessionNow()?.busy ?? false) || inField(e)) return false;
    return moves.standKey(e);
  }
  /** The room round an eye, or within a step of it, as in the thickness of a wall one walks through. */
  private roomRound(eye: api.Vec3): { readonly name: string } | null {
    const inPart = (p: api.Vec3): { readonly name: string } | null => {
      const id = walkedAt(this.d.host().design, p);
      return id === null ? null : (this.d.state.view?.rooms.find((r) => r.parts.includes(id)) ?? null);
    };
    // On a platform that is lower than a person it is the feet that say it.
    const low = placeOverFeet(this.d.host().design, this.d.ctx.moves.standingFeet, eye);
    const on = low && inPart(low);
    if (on) return on;
    const near = planRooms(this.d.state.view).filter((r) => eye[2] > r.floorZ && eye[2] < r.floorZ + Math.max(r.heightFt, UPRIGHT_FT));
    for (const [x, y] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1]] as const) {
      const r = near.find((o) => roomUnder([o], [eye[0] + x, eye[1] + y], o.floorZ));
      if (r) return r;
    }
    // A room that leans or turns is told by the walked part one's head is in.
    return inPart(eye);
  }
}
