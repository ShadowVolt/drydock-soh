// SPDX-License-Identifier: MIT
// Where in the ship something would stand or hang under the pointer: on a floor, a slope, a ledge, a wall, a ceiling or another thing, with the up there is there, in rooms of
// every kind. The tools that place ask it (../room-aim.ts, hang-tool.ts), the drag of a thing (drag-thing.ts), and Test a Route.
//
// A room is met where it is drawn, and by its record where nothing of it is (../../view/landing.ts, surfaceHit). The up is the core's (api.upAt), asked in the page for the very
// place: in a ring, a ball and a twisted hallway it is another one at every step.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { noAnswer } from '../../core-log';
import { surfaceHit } from '../../view/landing';
import { rowOf } from '../../view/part-rows';
import { offSurface } from '../../view/room-surfaces';
import type { InteriorDeps, InteriorDrawing, Px } from '../deps';
import { dot, plus } from '../draw';
import type { InteriorChange } from '../state';

/** A surface under the pointer that something can stand on or hang from. */
export interface Landing {
  /** The room it is of or in; null for none, as on the hull outside. */
  readonly room: RoomId | null;
  readonly on: 'floor' | 'wall' | 'ceiling' | 'thing';
  readonly at: api.Vec3;
  /** Out of the surface. */
  readonly normal: api.Vec3;
  /** Up, by the room's down there. */
  readonly up: api.Vec3;
  /** The thing in the room that it is on; null on the room itself and on the hull. */
  readonly object: number | null;
  /** As placeOn takes it. */
  readonly surface: api.ContentsSurface;
}
export interface Spot extends Landing {
  readonly room: RoomId;
}

/** A surface leaning less than 45 degrees is a floor, or a ceiling, as the core has it (rust/src/interior/contact.rs). */
export const LEVEL = Math.SQRT1_2;
/** How far off a surface a room's up is asked for: a kept room's is known at its walls; a found one has only its walked space to say so, which begins further in. */
const OFF_KEPT_FT = 0.5;
const OFF_FOUND_FT = 2;

/** The ups asked for in one ship: a pointer at rest, or a second tool, asks for the same place again. */
const LATELY = 64;
let ups: { readonly design: api.Design; readonly rooms: api.Companion['rooms']; readonly at: Map<string, api.Vec3> } | null = null;

/** The up in a room at a place on a surface that faces `normal`. */
export function upIn(d: Pick<InteriorDeps, 'host'>, room: RoomId | null, at: api.Vec3, normal: api.Vec3): api.Vec3 {
  const { design, companion } = d.host();
  const kept = room !== null && !isFound(room);
  const p = plus(at, normal, kept ? OFF_KEPT_FT : OFF_FOUND_FT);
  if (ups?.design !== design || ups.rooms !== companion.rooms) ups = { design, rooms: companion.rooms, at: new Map() };
  const key = `${kept ? room : ''} ${p.join()}`;
  const had = ups.at.get(key);
  if (had) return had;
  try {
    const up = api.upAt(design, companion, kept ? roomRefOf(room) : null, p);
    if (ups.at.size >= LATELY) ups.at.clear();
    ups.at.set(key, up);
    return up;
  } catch (err) {
    noAnswer('the up of a place', err);
    const f = kept ? companion.rooms?.rooms[room]?.frame : undefined;
    return f ? [f[2]!, f[6]!, f[10]!] : [0, 0, 1];
  }
}

type Rows = NonNullable<InteriorDeps['state']['view']>['rooms'];
/** Whose each part is, and whether it is of a room itself: by the list of rooms, which is another one after each step. */
const whose = new WeakMap<Rows, ReadonlyMap<number, { readonly rooms: readonly RoomId[]; readonly own: boolean }>>();
const NO_ROOMS: Rows = [];
function placeOfPart(d: Pick<InteriorDeps, 'state'>, part: number): { readonly rooms: readonly RoomId[]; readonly own: boolean } | undefined {
  const rows = d.state.view?.rooms ?? NO_ROOMS;
  let all = whose.get(rows);
  if (!all) {
    const m = new Map<number, { rooms: RoomId[]; own: boolean }>();
    for (const r of rows) {
      for (const [ids, own] of [[r.own, true], [r.contents, false]] as const) {
        for (const id of ids) {
          const x = m.get(id);
          if (!x) m.set(id, { rooms: [r.id], own });
          else {
            if (x.rooms.at(-1) !== r.id) x.rooms.push(r.id);
            x.own ||= own;
          }
        }
      }
    }
    whose.set(rows, (all = m));
  }
  return all.get(part);
}

/** The room a part is of or stands in: `picked` when it is that one's too, or no other's. */
export function roomOfPart(d: Pick<InteriorDeps, 'state'>, part: number, picked: RoomId | null = null): RoomId | null {
  const rooms = placeOfPart(d, part)?.rooms ?? [];
  return picked !== null && rooms.includes(picked) ? picked : (rooms[0] ?? picked);
}

function landing(d: InteriorDeps, hit: NonNullable<ReturnType<typeof surfaceHit>>, picked: RoomId | null): Landing {
  const part = 'part' in hit ? hit.part : null;
  const room = 'part' in hit ? roomOfPart(d, hit.part, picked) : hit.room;
  const { point: at, normal } = hit;
  const up = upIn(d, room, at, normal);
  // A room's own floor and walls carry nothing: only an object standing in one does.
  const shell = part === null || rowOf(d.host().design, part)?.type !== api.PART_TYPES.Mesh || (placeOfPart(d, part)?.own ?? false);
  const lean = dot(normal, up);
  return {
    room, at, normal, up, object: shell ? null : part,
    on: !shell ? 'thing' : lean > LEVEL ? 'floor' : lean < -LEVEL ? 'ceiling' : 'wall',
    surface: 'part' in hit ? { part: hit.part, face: hit.face, at } : { room: hit.room, side: hit.side, at: offSurface(hit) },
  };
}

/** What lies under `px`, past the parts in `leave`; null for nothing. `picked`: the room that is meant where a part is of several. */
export function landingAt(d: InteriorDeps, px: Px, leave: Iterable<number> = [], picked: RoomId | null = null): Landing | null {
  const { view } = d.ctx;
  const hit = surfaceHit(view.scene, view.viewport.ray(px as [number, number]), new Set([...view.shown.snapSkip(), ...leave]));
  return hit && (!('part' in hit) || hit.face >= 0) ? landing(d, hit, picked) : null;
}

/** The floor under a place on a wall or a ceiling, by the down there; null where there is none. */
export function floorBelow(d: InteriorDeps, on: Pick<Landing, 'at' | 'normal' | 'up' | 'room'>): Landing | null {
  const { view } = d.ctx;
  const from = plus(on.at, on.normal, OFF_KEPT_FT);
  const way = plus([0, 0, 0], on.up, -1);
  const hit = surfaceHit(view.scene, new THREE.Ray(new THREE.Vector3(...from), new THREE.Vector3(...way)), new Set(view.shown.snapSkip()));
  if (!hit || ('part' in hit && hit.face < 0)) return null;
  const l = landing(d, hit, on.room);
  return dot(l.normal, l.up) > LEVEL ? l : null;
}

export class AtPointer implements InteriorDrawing {
  constructor(protected readonly d: InteriorDeps) {}

  /** Where something would stand under `px`, in a room; null for nowhere. `leave`: parts the pointer goes through, as what is being dragged. */
  spot(px: Px, leave: Iterable<number> = []): Spot | null {
    const l = landingAt(this.d, px, leave);
    return l && l.room !== null ? { ...l, room: l.room } : null;
  }
  update(_what: ReadonlySet<InteriorChange>): void {}
  dispose(): void {}
}
