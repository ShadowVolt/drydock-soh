// SPDX-License-Identifier: MIT
// The answers behind placing and dragging: what there is to snap to, what follows, and a ship tried in a bay.
import * as api from '@drydock-soh/core/api';
import { drop, questions, type SnapPoints } from '@drydock-soh/core-rs';
import type { CraftAsk, GhostShape } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { trialEdits } from '../trial-edits';
import type { AnswersOf, InteriorOn } from './index';
import { withKept } from './kept';

/** The held ships read for a bay, by token: at most one is tried at a time, and the others are let go of. */
let craft: { readonly token: number; readonly bytes: Uint8Array; readonly design: api.Design } | null = null;

/** The held ship under `token`, read once into a design of its own, which never joins the document. */
function shipOf(on: InteriorOn, token: number): api.Design {
  const bytes = on.held(token);
  if (!bytes) {
    forgetCraft(token);
    throw Object.assign(new Error(TEXT.interior.bay.gone), { name: 'SohError' });
  }
  // The same number can stand for another file once another design was opened.
  if (craft?.token !== token || craft.bytes !== bytes) {
    forgetCraft();
    craft = { token, bytes, design: api.loadDesign(bytes) };
  }
  return craft.design;
}
/** The craft as bayFit takes it: a held file is read once a token into a design of its own, which never joins the document and is let go of when the file is (dropped with `forgetCraft`). */
export function craftOf(on: InteriorOn, c: CraftAsk): api.BayCraft {
  return 'held' in c ? { design: shipOf(on, c.held), gear: c.gear } : c;
}
/** Lets go of the design read for a bay from the file under `token`, or of any with no token. */
export function forgetCraft(token?: number): void {
  if (!craft || (token !== undefined && token !== craft.token)) return;
  const { design } = craft;
  craft = null;
  drop(design);
}

/** What of a ship is drawn as its ghost: its skin. What only the game reads, and what stands inside, would hide the fit. */
const SKIN: ReadonlySet<number> = new Set([api.PART_TYPES.Hull, api.PART_TYPES.Mesh, api.PART_TYPES.Window, api.PART_TYPES.Door, api.PART_TYPES.LandingGear, api.PART_TYPES.Turret]);

/** The held ship drawn whole in its own frame, with its landing gear in the state asked. */
export function ghostShape(on: InteriorOn, held: number, gear: api.DesignState['gear']): GhostShape {
  const design = shipOf(on, held);
  const state: api.DesignState = { ...api.FLIGHT_STATE, doors: 'closed', gear };
  const whole = { design, companion: api.EMPTY_COMPANION } as never;
  const table = questions.partTable(whole);
  const drawn = Array.from(table.id).flatMap((id, i) => {
    const type = table.type[i]!;
    if (!SKIN.has(type)) return [];
    const of = type === api.PART_TYPES.Door || type === api.PART_TYPES.LandingGear ? api.partStateIn(design, id, state) : null;
    const a = questions.drawPart(whole, id, of);
    return a && a.position.length ? [a] : [];
  });
  const join = (of: 'position' | 'normal'): Float32Array => {
    const out = new Float32Array(drawn.reduce((n, a) => n + a[of].length, 0));
    let at = 0;
    for (const a of drawn) {
      out.set(a[of], at);
      at += a[of].length;
    }
    return out;
  };
  const positions = join('position');
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < positions.length; i++) {
    const k = i % 3;
    min[k] = Math.min(min[k]!, positions[i]!);
    max[k] = Math.max(max[k]!, positions[i]!);
  }
  return { name: design.name ?? '', positions, normals: join('normal'), box: positions.length ? { min, max } : { min: [0, 0, 0], max: [0, 0, 0] } };
}

/** The closed Hull parts `at` lies inside of. */
function hullRound(on: InteriorOn, at: api.Vec3): readonly number[] {
  const table = questions.partTable(on.handle);
  // Its box first: that is quick, and the inside test alone would take a loose sheet under the place for a hull round it.
  const boxed = (id: number): boolean => {
    const c = questions.corners(on.handle, id);
    return [0, 1, 2].every((k) => {
      let [lo, hi] = [Infinity, -Infinity];
      for (let i = k; i < c.length; i += 3) [lo, hi] = [Math.min(lo, c[i]!), Math.max(hi, c[i]!)];
      return lo < at[k]! && hi > at[k]!;
    });
  };
  return Array.from(table.id).filter((id, i) => table.type[i] === api.PART_TYPES.Hull && boxed(id) && api.isInsideFaces(api.facesOf(on.design, id), at));
}

/** What there is to snap to with the rooms `leave` gone from the ship, and those cut out of them, which go along. A found room has no points. */
function snapsWithout(on: InteriorOn, near: api.Box, leave: readonly api.RoomRef[]): SnapPoints {
  const rooms = on.companion.rooms?.rooms ?? {};
  const gone = new Set(leave.filter((k): k is string => typeof k === 'string' && Object.hasOwn(rooms, k)));
  for (const k of gone) for (const inner of rooms[k]!.inside) if (Object.hasOwn(rooms, inner)) gone.add(inner);
  if (!gone.size) return questions.snapPoints(on.handle, near);
  return trialEdits(on as never, [...gone].map((k) => api.removeRoom(k)), (t) => questions.snapPoints({ design: t.design, companion: t.companion } as never, near));
}

export const placingAnswers: AnswersOf<'snaps' | 'propose' | 'hullRound' | 'follow' | 'bay' | 'ghost'> = {
  snaps: (on, a) => snapsWithout(on, a.near, a.leave),
  propose: (on, a) => api.proposeRoom(on.design, a.at, on.companion),
  hullRound: (on, a) => hullRound(on, a.at),
  follow: (on, a) => questions.planFollow(on.handle, a.moves),
  // A found room is tried as it would be once Drydock keeps track of it.
  bay: (on, a) => withKept(on, a.room, (o, key) => api.bayFit(o.design, o.companion, key, craftOf(on, a.craft), a.how)),
  ghost: (on, a) => ghostShape(on, a.held, a.gear),
};
