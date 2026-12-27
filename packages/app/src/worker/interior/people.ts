// SPDX-License-Identifier: MIT
// The answers behind what a room does, what stops people, crew paths and routes.
import * as api from '@drydock-soh/core/api';
import type { CrewAt, CrewNow, RoomUse, RouteEnd, SavedRoute } from '../../shared/interior-protocol';
import type { AnswersOf, InteriorOn } from './index';
import { withKept } from './kept';
import { tellAll } from './namesakes';

/** The place of a route's end; core's words when a part has no crew spot. */
export function placeOfEnd(on: Pick<InteriorOn, 'design'>, end: RouteEnd): api.Vec3 {
  if ('at' in end) return end.at;
  const spot = api.crewSpots(on.design, end.part).find((s) => s.kind !== 'patient');
  if (!spot) throw Object.assign(new Error(api.getPart(on.design, end.part) ? `part ${end.part} has no place for crew, so no route can start or end at it.` : `there is no part ${end.part} in this design.`), { name: 'SohError' });
  return spot.at;
}

/** The saved routes of the design asked about last: each is walked again only when something changed. */
const walked = new WeakMap<api.Design, { readonly probes: api.Companion['probes']; readonly rooms: api.Companion['rooms']; readonly routes: readonly SavedRoute[] }>();

/** The saved routes (the companion's probes), each walked in its own state. */
export function savedRoutes(on: Pick<InteriorOn, 'design' | 'companion'>): readonly SavedRoute[] {
  const { probes, rooms } = on.companion;
  const had = walked.get(on.design);
  if (had && had.probes === probes && had.rooms === rooms) return had.routes;
  const routes = probes.map((p): SavedRoute => {
    try {
      const r = api.routeInShip(on.design, on.companion, placeOfEnd(on, p.from), placeOfEnd(on, p.to), p.state);
      const ok = getsThere(r);
      return { name: p.name, ok, needsLift: !r.walk.ok && ok, why: ok ? null : (r.walk.failure?.text ?? (r.notes.join(' ') || null)) };
    } catch (e) {
      // An end that is gone breaks this route, not the list.
      if (!(e instanceof Error && e.name === 'SohError')) throw e;
      return { name: p.name, ok: false, needsLift: false, why: e.message };
    }
  });
  walked.set(on.design, { probes, rooms, routes });
  return routes;
}

/** The uses with what tells each station and seat from the others of its name: each has an operator of its own, so none may stand for two. */
function usesApart(on: Pick<InteriorOn, 'design' | 'companion'>, uses: readonly api.RoomDoes[]): readonly RoomUse[] {
  const placed = uses.flatMap((u, i) => {
    const part = u.parts[0];
    const corners = (u.kind === 'station' || u.kind === 'seat') && part !== undefined ? api.facesOf(on.design, part).flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos))) : [];
    if (!corners.length) return [];
    const mid = (k: 0 | 1 | 2): number => corners.reduce((sum, c) => sum + c[k], 0) / corners.length;
    const name = on.companion.names[String(part)] ?? api.getPart(on.design, part!)?.type;
    return [{ i, name: `${u.kind} ${name}`, at: [mid(0), mid(1), mid(2)] as api.Vec3 }];
  });
  const words = new Map(tellAll(placed).map((w, k) => [placed[k]!.i, w]));
  return uses.map((u, i) => ({ ...u, apart: words.get(i) ?? null }));
}

/** The objects that stop people: those with a barrier Drydock keeps for them, and barriers somebody made by hand. */
export function solidParts(on: Pick<InteriorOn, 'design' | 'companion'>): readonly number[] {
  const out = new Set<number>();
  const kept = new Set<number>();
  const owners = [...Object.values(on.companion.rooms?.rooms ?? {}), ...Object.values(on.companion.rooms?.links ?? {})];
  for (const p of owners.flatMap((o) => o.parts)) {
    if (p.part === null) continue;
    kept.add(p.part);
    // The key of an object's barrier begins with the object's number: "12.block", "12.0".
    const of = p.job === 'solid' ? /^(\d+)\./.exec(p.key) : null;
    if (of && api.getPart(on.design, Number(of[1]))) out.add(Number(of[1]));
  }
  for (const p of on.design.parts) if (p.type === api.PART_TYPES.Barrier && !kept.has(p.id)) out.add(p.id);
  return [...out];
}

/** Whether somebody gets there on a route: the game lays one through a door that stays shut before them, or over a path that runs into something, but nobody passes. */
export const getsThere = (r: api.ShipRoute): boolean => (r.walk.ok || (r.withLifts?.ok ?? false)) && r.stoppedAt === null && r.runsInto === null;

const P = api.PART_TYPES;
const POSTS: ReadonlySet<number> = new Set([P.TroopPost, P.CitizenPost, P.LivestockPost]);
const isBerth = (type: number): boolean => type >= P.BerthCapt && type <= P.BerthTroop;
/** Asked again for the same ship and the same doors, it is the same answer. */
const crews = new WeakMap<api.Design, { readonly rooms: api.Companion['rooms']; readonly names: api.Companion['names']; readonly state: string; readonly now: CrewNow }>();

/** Everybody aboard: who starts where, which station they take (core's crewReach, the game's rule), and their way there. */
export function crewNow(on: Pick<InteriorOn, 'design' | 'companion'>, state: api.DesignState): CrewNow {
  const { design, companion } = on;
  const key = JSON.stringify(state);
  const had = crews.get(design);
  if (had && had.rooms === companion.rooms && had.names === companion.names && had.state === key) return had.now;
  const spots = new Map<number, api.CrewSpot>();
  for (const s of api.crewSpots(design)) if (s.kind !== 'patient' && !spots.has(s.partId)) spots.set(s.partId, s);
  const reach = new Map(api.crewReach(design).map((r) => [r.berth, r]));
  const people = design.parts.filter((p) => isBerth(p.type) || POSTS.has(p.type)).flatMap((p): CrewAt[] => {
    const spot = spots.get(p.id);
    if (!spot) return [];
    const r = reach.get(p.id);
    const to = r?.station == null ? null : (spots.get(r.station)?.at ?? null);
    const route = to && r?.how !== 'berth' ? api.routeInShip(design, companion, spot.at, to, state) : null;
    return [{
      berth: p.id, at: spot.at, up: api.upAt(design, companion, null, spot.at), facing: spot.facing, lies: isBerth(p.type), works: r !== undefined, station: r?.station ?? null, to, route,
      gets: route === null || getsThere(route),
    }];
  });
  const graph = api.pathGraph(design, state);
  const ways = graph.segments.map((s) => [graph.nodes[s.a]!.at, graph.nodes[s.b]!.at] as const);
  const now: CrewNow = { people, ways };
  crews.set(design, { rooms: companion.rooms, names: companion.names, state: key, now });
  return now;
}

export const peopleAnswers: AnswersOf<'uses' | 'crew' | 'solid' | 'solids' | 'route' | 'savedRoutes' | 'firing' | 'crewSegments' | 'pathScore'> = {
  uses: (on, a) => withKept(on, a.room, (o, key) => usesApart(o, api.roomUses(o.design, o.companion, key))),
  solid: (on, a) => a.parts.map((p) => api.solidityOf(on.design, on.companion, p)),
  solids: (on) => solidParts(on),
  route: (on, a) => api.routeInShip(on.design, on.companion, placeOfEnd(on, a.from), placeOfEnd(on, a.to), a.state),
  crew: (on, a) => crewNow(on, a.state),
  savedRoutes: (on) => savedRoutes(on),
  firing: (on, a) => api.firingPoint(on.design, on.companion, a.part),
  crewSegments: (on, a) => withKept(on, a.room, (o, key) => api.crewSegments(o.design, o.companion, key)),
  pathScore: (on) => api.pathScore(on.design, on.companion),
};
