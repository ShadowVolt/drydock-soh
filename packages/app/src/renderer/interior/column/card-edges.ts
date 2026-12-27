// SPDX-License-Identifier: MIT
// The card's "Edges": the sides of a room's floor, each open or held by an unseen barrier, and all of them at once. The side whose row is pointed at lights up in the view. A side
// that the hull or a window holds isn't among them, as there is nothing to choose. With several rooms picked there is only the choice for all sides of all of them.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { el, setText, syncChildren } from '../../systems/dom';
import { labelOf } from '../../view/picking';
import { reportRefusal } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { INK, Sketchpad } from '../draw';
import { Follower } from '../follow';
import { Choice, row } from '../joint-form';
import { commitRooms, inTurn, roomsLocked } from '../room-edits';
import type { InteriorChange } from '../state';
import type { CardRow, MakeRow } from './card-row';
import { recordOf } from './room-set';

const T = TEXT.interior.card.edges;
const ALL = 'all';
/** Rows at most, and rooms: a round model has a side for every flat of its wall, and what is more goes by All Sides. */
const MOST_SIDES = 40;
const MOST_ROOMS = 24;

export interface Side {
  readonly key: string;
  /** `joined`: another room or a hallway goes on there, which nobody is held from. */
  readonly is: 'open' | 'held' | 'joined';
  /** Its line on the floor, one stretch for each flat of a curved side. */
  readonly lines: readonly (readonly [api.Vec3, api.Vec3])[];
  /** The barrier that holds it, where that is none of Drydock's: it stays whatever is chosen. */
  readonly by: number | null;
}

/** The edges that Drydock's own barriers stand at. */
const barriersOf = (r: api.RoomRecord | null): ReadonlySet<string> => new Set(r?.parts.flatMap((p) => (p.job === 'edge' && p.whose === 'drydock' && p.part !== null ? [p.key] : [])));

/**
 * The sides that are open, held by a barrier or joined to something, in the core's order. `barriers`: the edges that have one of Drydock's, which are held even where the core finds
 * a way past it, as it does outside the ship's hull.
 */
export function sidesOf(edges: readonly api.RoomEdge[], barriers: ReadonlySet<string>): readonly Side[] {
  const by = new Map<string, api.RoomEdge[]>();
  for (const e of edges) by.set(e.key, [...(by.get(e.key) ?? []), e]);
  return [...by].flatMap(([key, all]): Side[] => {
    const has = (...holds: api.EdgeHolds[]): api.RoomEdge | undefined => all.find((e) => holds.includes(e.holds));
    const own = barriers.has(key);
    const is = own ? 'held' : has('open', 'no') ? 'open' : has('barrier') ? 'held' : has('goes-on') ? 'joined' : null;
    return is ? [{ key, is, lines: all.map((e) => [e.a, e.b] as const), by: is === 'held' && !own ? has('barrier')!.by : null }] : [];
  });
}

/** What the closed row says; null where there is nothing to choose. */
export function edgeWords(sides: readonly Side[]): string | null {
  const [held, open] = (['held', 'open'] as const).map((is) => sides.filter((s) => s.is === is).length) as [number, number];
  if (!held && !open) return null;
  return !held ? T.open : !open ? T.held : T.said(held, held + open);
}

class EdgesRow implements CardRow {
  readonly id = 'edges';
  readonly element = el('div');
  private readonly all: Choice<'open' | 'held'>;
  private readonly sides = new Map<string, { readonly choice: Choice<'open' | 'held'>; readonly joined: HTMLElement }>();
  private readonly more = el('p', 'note');
  private readonly pad: Sketchpad;
  /** Each room's sides, as they were last told, and the rooms whose are of the design as it is now. */
  private readonly known = new Map<RoomId, readonly Side[]>();
  private readonly fresh = new Set<RoomId>();
  private readonly follower: Follower<'edges'>;
  private asked: RoomId | null = null;
  /** The side whose row is pointed at. */
  private hot: string | null = null;
  private host: DocumentHost;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    this.host = d.host();
    this.pad = new Sketchpad(d, 'the edge pointed at');
    this.all = this.choiceOf(ALL, T.all);
    this.follower = new Follower<'edges'>({
      host: () => d.host(),
      ask: () => {
        this.asked = this.rooms().find((id) => !this.fresh.has(id)) ?? null;
        return this.asked === null ? null : { kind: 'edges', room: roomRefOf(this.asked) };
      },
      got: (edges) => this.got(sidesOf(edges, barriersOf(recordOf(d, this.asked!)))),
      // Nothing to choose, of a room that is gone or that can't be read.
      failed: () => this.got([]),
    });
    this.follower.changed();
    this.draw();
  }

  says(): string | null {
    const rooms = this.rooms();
    if (!rooms.length || rooms.some((id) => !this.known.has(id)) || roomsLocked(this.d.host().companion) !== null) return null;
    return edgeWords(this.now());
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) this.fresh.clear();
    if (this.d.host() !== this.host) {
      this.host = this.d.host();
      this.known.clear();
    }
    if (what.has('rooms')) this.hot = null;
    if (what.has('rooms') || what.has('design') || what.has('view')) this.follower.changed();
    this.draw();
  }
  dispose(): void {
    this.follower.stop();
    this.pad.dispose();
    this.element.remove();
  }

  /** The picked rooms people can be in; none of very many. */
  private rooms(): readonly RoomId[] {
    const { state } = this.d;
    const rooms = state.rooms.filter((id) => state.row(id)?.kind !== 'look-only');
    return rooms.length > MOST_ROOMS ? [] : rooms;
  }
  private now(): readonly Side[] {
    return this.rooms().flatMap((id) => this.known.get(id) ?? []);
  }
  private got(sides: readonly Side[]): void {
    if (this.asked === null) return;
    this.known.set(this.asked, sides);
    this.fresh.add(this.asked);
    // The next of several rooms.
    this.follower.changed();
    this.draw();
  }

  // ------------------------------------------------------------------ setting

  private set(key: string, open: boolean): void {
    const { d } = this;
    const sides = (id: RoomId): readonly Side[] => (this.known.get(id) ?? []).filter((s) => s.is !== 'joined' && (key === ALL || s.key === key));
    // Those that it changes something in.
    const rooms = this.rooms().filter((id) => sides(id).some((s) => (s.is === 'open') !== open));
    if (!rooms.length) return;
    const edits = (id: RoomId): readonly api.Edit[] => {
      // A barrier that was deleted by hand comes back only when it is handed back.
      const gone = open ? [] : (recordOf(d, id)?.parts.filter((p) => p.job === 'edge' && p.part === null && sides(id).some((s) => s.key === p.key)) ?? []);
      return [api.setRoomEdge(roomRefOf(id), key, open), ...gone.map((p) => api.letDrydockKeep(id, 'edge', p.key))];
    };
    void inTurn(d, () => commitRooms(d, open ? T.label.open : T.label.hold, rooms, rooms.flatMap(edits))).catch((e: unknown) => reportRefusal(e, d.ctx.status)).then(() => this.draw());
  }

  // ------------------------------------------------------------------ drawing

  private choiceOf(key: string, word: string): Choice<'open' | 'held'> {
    const choice = new Choice<'open' | 'held'>(word, [['open', T.open], ['held', T.held]], (k) => this.set(key, k === 'open'), `${T.open}: ${T.openTip}\n${T.held}: ${T.heldTip}`);
    this.lights(choice.el, key);
    return choice;
  }
  private lights(e: HTMLElement, key: string): void {
    const to = (hot: string | null) => (): void => {
      this.hot = hot;
      this.light();
    };
    e.addEventListener('pointerenter', to(key));
    e.addEventListener('pointerleave', to(null));
  }
  private light(): void {
    const { hot } = this;
    const lines = hot === null || this.element.hidden ? [] : this.now().filter((s) => (hot === ALL ? s.is !== 'joined' : s.key === hot)).flatMap((s) => s.lines);
    this.pad.lines(lines.map((points) => ({ points, color: INK.hot })));
    this.pad.dots(lines.flat().map((at) => ({ at, color: INK.hot })));
  }

  private draw(): void {
    const now = this.now();
    const [held, open] = [now.filter((s) => s.is === 'held'), now.filter((s) => s.is === 'open')];
    const one = this.rooms().length === 1 ? this.rooms()[0]! : null;
    this.all.show(held.length && open.length ? null : held.length ? 'held' : open.length ? 'open' : null);
    this.all.can('open', (!open.length && held.every((s) => s.by !== null) && held[0] && this.others(held[0])) || true);
    const listed = one === null || now.length < 2 ? [] : now.slice(0, MOST_SIDES);
    const rows = listed.map((s, i) => this.rowOf(s, i + 1));
    for (const [name, r] of this.sides) if (!rows.includes(r.choice.el) && !rows.includes(r.joined)) this.sides.delete(name);
    setText(this.more, TEXT.interior.problems.more(now.length - listed.length));
    syncChildren(this.element, [this.all.el, ...rows, ...(listed.length && listed.length < now.length ? [this.more] : [])]);
    this.light();
    this.again();
  }
  private rowOf(s: Side, n: number): HTMLElement {
    const name = `${n} ${s.key}`;
    let r = this.sides.get(name);
    if (!r) {
      const joined = row(T.side(n), el('span', undefined, T.joined));
      this.lights(joined, s.key);
      this.sides.set(name, (r = { choice: this.choiceOf(s.key, T.side(n)), joined }));
    }
    if (s.is === 'joined') return r.joined;
    r.choice.show(s.is);
    r.choice.can('open', this.others(s) ?? true);
    return r.choice.el;
  }
  /** Why a side can't be opened here; null when it can. */
  private others(s: Side): string | null {
    return s.by === null ? null : T.heldBy(labelOf(this.d.host(), s.by) ?? '');
  }
}

export const edgesRow: MakeRow = (d, again) => new EdgesRow(d, again);
