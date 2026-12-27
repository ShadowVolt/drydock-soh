// SPDX-License-Identifier: MIT
// The areas of a room, for gravity and for light alike: the first covers what the others don't name, and each other one
// names pieces of the walked space. A choice is made at once, as one step. It is held here until that step is there, and a
// down's middle while it is dragged or typed, so that the panel, the grips in the view and the counts all go by the same one.
import * as api from '@drydock-soh/core/api';
import { roomRefOf } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { partRows } from '../view/part-rows';
import { pickedRoom } from './costs';
import type { InteriorDeps } from './deps';
import { heightOf, into, piecesIn, placed, wallTop } from './draw';
import { commitRooms, inTurn } from './room-edits';

/** The down of a room nobody said another of: out of its floor. */
export const FLAT: api.GravityArea = { mode: 'on', down: { kind: 'flat', dir: [0, 0, -1] }, middle: 'nobody', pieces: null };

/**
 * `now` with `pieces` set to `to`. Null: the whole room is one area. An empty list: the first area alone, which has what no
 * other names. Else those pieces are an area: the one that has just them is changed in its place, and others give theirs up.
 */
function areasWith<T extends { readonly pieces: readonly string[] | null }>(now: readonly T[], pieces: readonly string[] | null, to: (was: T | undefined) => Omit<T, 'pieces'>, first: T): readonly T[] {
  const [rest = first, ...named] = now;
  const made = (was: T | undefined, of: readonly string[] | null): T => ({ ...to(was), pieces: of }) as T;
  // An area that names no piece at all is a light's carrier: no place of the room is in it, so it stays.
  if (pieces === null) return [made(rest, null), ...named.filter((a) => a.pieces?.length === 0)];
  if (!pieces.length) return [made(rest, rest.pieces), ...named];
  const same = (a: T): boolean => a.pieces?.length === pieces.length && pieces.every((id) => a.pieces!.includes(id));
  if (named.some(same)) return [rest, ...named.map((a) => (same(a) ? made(a, a.pieces) : a))];
  const left = named.flatMap((a) => {
    if (!a.pieces?.length) return [a];
    const own = a.pieces.filter((id) => !pieces.includes(id));
    return own.length ? [{ ...a, pieces: own }] : [];
  });
  return [rest, ...left, made(undefined, [...pieces])];
}

/** The gravity areas of a room with `pieces` set to `to`: what setRoom takes, whole. `pieces` as in areasWith. */
export function gravityWith(now: readonly api.GravityArea[], pieces: readonly string[] | null, to: Omit<api.GravityArea, 'pieces'>): readonly api.GravityArea[] {
  return areasWith(now, pieces, () => to, FLAT);
}
/** The same for light. An area that is there keeps its group; a new one gets `group`, which no part of the ship has yet (freeGroup). */
export function lightWith(now: readonly api.LightArea[], pieces: readonly string[] | null, to: Pick<api.LightArea, 'light' | 'sunlit'>, group: string): readonly api.LightArea[] {
  return areasWith(now, pieces, (was) => ({ light: to.light, sunlit: to.sunlit, group: was?.group ?? group }), { group, light: 'Bright', sunlit: false, pieces: null });
}
/** The pieces that change area `at` alone, as gravityWith and lightWith take them. */
export const piecesOfArea = (areas: readonly { readonly pieces: readonly string[] | null }[], at: number): readonly string[] | null => (areas.length < 2 ? null : at === 0 ? [] : (areas[at]?.pieces ?? null));

/** `name`, or "name 2" and on, whichever no part and no light in the ship has. */
export function freeGroup(d: InteriorDeps, name: string): string {
  const host = d.host();
  const used = new Set([...partRows(host.design).map((p) => p.group), ...Object.values(host.companion.rooms?.rooms ?? {}).flatMap((r) => r.light.map((l) => l.group))]);
  let n = 1;
  while (used.has(n === 1 ? name : `${name} ${n}`)) n++;
  return n === 1 ? name : `${name} ${n}`;
}

/** The pieces an area can be made of: those of the walked space. A run, a model and a fit with facets have none. */
export function walkedPieces(r: api.RoomRecord): readonly api.Piece[] {
  return piecesIn(r.walked === 'seen' ? r.seen : r.walked);
}

/** The box round a room in its own frame: its pieces, its run, or the parts it is made of. */
export function roomBox(d: InteriorDeps, r: api.RoomRecord): api.Box {
  const s = r.walked === 'seen' || r.walked === null ? r.seen : r.walked;
  const points: api.Vec3[] = piecesIn(s).flatMap((p) => p.outline.flatMap(({ at }): api.Vec3[] => [[at[0], at[1], heightOf(p.floor, at)], [at[0], at[1], wallTop(p.ceiling, at)]]));
  if (s.kind === 'run') {
    const { run } = s;
    for (const [x, y, z] of [run.start, ...run.legs.map((l) => l.to)]) points.push([x - run.width / 2, y - run.width / 2, z], [x + run.width / 2, y + run.width / 2, z + run.height]);
  }
  if (s.kind === 'body') points.push(...s.body.points.map((p) => placed(s.body.frame, p.at)));
  if (!points.length) {
    const b = d.ctx.view.scene.boxOf(s.kind === 'fit' ? s.of : s.kind === 'parts' || s.kind === 'hull' ? s.ids : r.parts.flatMap((p) => p.part ?? []));
    if (b) for (let i = 0; i < 8; i++) points.push(into(r.frame, [i & 1 ? b.max[0] : b.min[0], i & 2 ? b.max[1] : b.min[1], i & 4 ? b.max[2] : b.min[2]]));
  }
  if (!points.length) return { min: [0, 0, 0], max: [0, 0, 0] };
  const of = (f: (...n: number[]) => number): api.Vec3 => [0, 1, 2].map((k) => f(...points.map((p) => p[k]!))) as unknown as api.Vec3;
  return { min: of(Math.min), max: of(Math.max) };
}

/** `v` as text that is the same however its keys are ordered. */
export const inOrder = (v: unknown): string =>
  JSON.stringify(v, (_, x: unknown) => (x !== null && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x));

interface Areas {
  readonly gravity: readonly api.GravityArea[];
  readonly light: readonly api.LightArea[];
}
export type AreaKind = keyof Areas;

const drafts = new WeakMap<InteriorDeps, RoomDraft>();
/** The tab's one draft: the panel and the grips share it. */
export function draftOf(d: InteriorDeps): RoomDraft {
  let x = drafts.get(d);
  if (!x) drafts.set(d, (x = new RoomDraft(d)));
  return x;
}

/** The picked room's areas as they are being set up, and which one of each the panel shows. */
export class RoomDraft {
  private roomNow: string | null = null;
  private readonly at: Record<AreaKind, number> = { gravity: 0, light: 0 };
  private readonly made: { gravity: Areas['gravity'] | null; light: Areas['light'] | null } = { gravity: null, light: null };
  /** What each was set up from: a step that changes that ends it. */
  private readonly from: Record<AreaKind, string> = { gravity: '', light: '' };
  private readonly listeners = new Set<() => void>();
  /** The design the room is of. */
  private host: DocumentHost | null = null;
  /** How many of its own steps are on their way. */
  private making = 0;

  constructor(private readonly d: InteriorDeps) {}

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  get room(): string | null {
    return this.roomNow;
  }
  get record(): api.RoomRecord | null {
    return pickedRoom(this.d)?.record ?? null;
  }
  /** The areas as they are set up, or as the room has them. */
  areas<K extends AreaKind>(kind: K): Areas[K] {
    return (this.made[kind] ?? this.stored(kind)) as Areas[K];
  }
  /** The room's own, without the light areas of a Dim room's fixes: the Room light panel has those, and core keeps them whatever is set here. */
  private stored(kind: AreaKind): Areas[AreaKind] {
    const r = this.record;
    return kind === 'light' ? (r?.light.filter((l) => !l.fix) ?? []) : (r?.gravity ?? []);
  }
  /** Whether something is held that the room doesn't have yet. */
  has(kind: AreaKind): boolean {
    return this.made[kind] !== null;
  }
  shown(kind: AreaKind): number {
    return Math.min(this.at[kind], Math.max(0, this.areas(kind).length - 1));
  }
  show(kind: AreaKind, at: number): void {
    this.at[kind] = at;
    this.tell();
  }
  /** Makes the areas so, one step, showing `at`. */
  set<K extends AreaKind>(kind: K, areas: Areas[K], at = this.shown(kind)): void {
    this.hold(kind, areas, at);
    void this.take(kind);
  }
  /** Shows the areas so without a step, until `take` or `drop`; the same as the room has is nothing held. */
  hold<K extends AreaKind>(kind: K, areas: Areas[K], at = this.shown(kind)): void {
    const r = this.record;
    if (!r) return;
    // With a step on its way, what the room has now is not what it is about to have.
    this.made[kind] = !this.making && inOrder(areas) === inOrder(this.stored(kind)) ? null : (areas as never);
    this.from[kind] = this.basis(r, kind);
    this.at[kind] = at;
    this.tell();
  }
  /** Makes what is held, one step. */
  async take(kind: AreaKind): Promise<void> {
    const areas = this.made[kind];
    const { room } = this;
    if (!areas || room === null) return;
    this.making++;
    try {
      await inTurn(this.d, () => commitRooms(this.d, TEXT.interior.gravity.label[kind], [room], [api.setRoom(roomRefOf(room), { [kind]: areas })], (notes) => notes.join(' ') || null));
    } finally {
      this.making--;
      // A later choice may be on its way still: that one stays shown.
      if (this.made[kind] === areas) this.made[kind] = null;
      this.tell();
    }
  }
  drop(kind: AreaKind): void {
    if (this.made[kind] === null) return;
    this.made[kind] = null;
    this.tell();
  }

  /** The state or the design changed. Asked by each who shows it, in any order. */
  follow(): void {
    const picked = pickedRoom(this.d);
    const room = picked?.record ? picked.id : null;
    if (room !== this.roomNow) {
      // Nothing of it is there to come back to, so that is said, but for a room that went with its design.
      if (!this.making && (this.made.gravity || this.made.light) && this.d.host() === this.host) this.d.ctx.status(TEXT.interior.gravity.left, 'warning');
      this.host = this.d.host();
      this.roomNow = room;
      this.made.gravity = this.made.light = null;
      this.at.gravity = this.at.light = 0;
      return this.tell();
    }
    if (!picked?.record || this.making) return;
    for (const kind of ['gravity', 'light'] as const) {
      if (this.made[kind] === null || this.basis(picked.record, kind) === this.from[kind]) continue;
      this.drop(kind);
      this.d.ctx.status(TEXT.interior.gravity.dropped, 'warning');
    }
  }

  private basis(r: api.RoomRecord, kind: AreaKind): string {
    return inOrder([r[kind], walkedPieces(r).map((p) => p.id)]);
  }
  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }
}
