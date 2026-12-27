// SPDX-License-Identifier: MIT
// Rooms, where Model has Parts: the groups the user made, by name, then the other rooms, those on the highest floor first; with search, each room's area, and a mark on each that
// something is wrong with. A platform stands under its room. Under them all stand the ship's ways in and its lifts. Pointing at a row turns its room white in the view (d.held.pointRoom), a click picks it, Shift adds,
// F2 or a double click names it, and the small person at a row's end stands in it.
//
// It has to stay quick with 500 rooms: only the rows in sight are made, all of one height, and what a search reads is worked out once for each list the worker sends.
import * as api from '@drydock-soh/core/api';
import type { LinkView, RoomId, RoomListRow, RoomsView } from '../../../shared/interior-protocol';
import { RENAME_KEY, shownOf } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { rowsInSight } from '../../model/outliner-rows';
import { pressed } from '../../pressed-control';
import { icon } from '../../icons';
import { areaWords } from '../../surface/use-words';
import { el, setText } from '../../systems/dom';
import { labelOf, nameIn } from '../../view/picking';
import { partRows } from '../../view/part-rows';
import { groupsOf } from '../../view/things';
import { commitEditsOrReport } from '../../workspaces';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { button, Check, TypedField } from '../fields';
import { Follower } from '../follow';
import { Joints } from '../joint-record';
import { roomsLocked } from '../room-edits';
import { nameRefused, renameRoom } from '../room-names';
import { standInRoom } from '../stand-in';
import { SAME_FLOOR_FT, type InteriorChange } from '../state';

const ROW_PX = 24;
/** Rows made past each end of what is in sight, so a turn of the wheel meets drawn ones. */
const EXTRA = 6;
/** How far a row in a group stands in, px. */
const STEP_PX = 12;

// ------------------------------------------------------------------ what the rows are, without a page

type Groups = NonNullable<api.Companion['groups']>;
type Worst = RoomListRow['worst'];
export type ListLine =
  | { readonly kind: 'group'; readonly id: string; readonly name: string; readonly rooms: readonly RoomListRow[]; readonly open: boolean; readonly depth: number }
  | { readonly kind: 'room'; readonly id: string; readonly row: RoomListRow; readonly depth: number }
  | { readonly kind: 'head' | 'none'; readonly id: string; readonly words: string }
  | { readonly kind: 'way'; readonly id: string; readonly link: LinkView }
  | { readonly kind: 'lift'; readonly id: string; readonly lift: api.LiftDependents; readonly name: string };

const byName = new Intl.Collator('en-US', { numeric: true, sensitivity: 'base' });

/** The rooms in the order of the list, each with what a search reads, made once for each list. */
const read = new WeakMap<readonly RoomListRow[], readonly { readonly row: RoomListRow; readonly text: string }[]>();
function inOrder(rooms: readonly RoomListRow[]): readonly { readonly row: RoomListRow; readonly text: string }[] {
  const had = read.get(rooms);
  if (had) return had;
  // Floors near each other in height are one, counted from the top.
  const steps: number[] = [];
  for (const z of rooms.flatMap((r) => r.floorFt ?? []).sort((a, b) => b - a)) if (!steps.length || steps.at(-1)! - z > SAME_FLOOR_FT) steps.push(z);
  const all = rooms.map((row) => ({ row, text: `${row.name} ${row.apart ?? ''}`.toLowerCase(), floor: row.floorFt === null ? steps.length : steps.findIndex((z) => z - row.floorFt! <= SAME_FLOOR_FT) }));
  all.sort((a, b) => a.floor - b.floor || byName.compare(a.row.name, b.row.name) || (a.row.id < b.row.id ? -1 : 1));
  read.set(rooms, all);
  return all;
}
const wordsOf = (search: string): string[] => search.trim().toLowerCase().split(/\s+/).filter(Boolean);

/**
 * The rooms `search` leaves, the highest floor first, on each by name as people sort them ("Room 2" before "Room 10"), and rooms with no level
 * floor last. With `bytes`, by what each takes of the ship instead, the largest first.
 */
export function listed(rooms: readonly RoomListRow[], search: string, bytes?: ReadonlyMap<string, number>): readonly RoomListRow[] {
  const words = wordsOf(search);
  const left = inOrder(rooms).flatMap((r) => (words.every((w) => r.text.includes(w)) ? [r.row] : []));
  return bytes ? [...left].sort((a, b) => (bytes.get(b.id) ?? 0) - (bytes.get(a.id) ?? 0)) : left;
}

const WORSE: Readonly<Record<NonNullable<Worst>, number>> = { note: 1, warning: 2, error: 3 };
/** The worst of some rooms' problems. */
export const worstOf = (rooms: readonly Pick<RoomListRow, 'worst'>[]): Worst => rooms.reduce<Worst>((m, r) => (r.worst !== null && (m === null || WORSE[r.worst] > WORSE[m]) ? r.worst : m), null);

/**
 * The groups with rooms in them and the rooms, as the list has them, each room with its platforms under it. A closed group is one row. A search opens every group it finds
 * something in, and a group or a room whose own name it finds keeps all that stands under it. By cost each stands for itself: it is the largest one that is looked for.
 */
export function roomLines(rooms: readonly RoomListRow[], groups: Groups, search: string, open: ReadonlySet<string>, bytes?: ReadonlyMap<string, number>): readonly ListLine[] {
  const line = (row: RoomListRow, depth: number): ListLine => ({ kind: 'room', id: row.id, row, depth });
  if (bytes) return listed(rooms, search, bytes).map((r) => line(r, 0));
  const words = wordsOf(search);
  const home = new Map<string, string>();
  for (const [key, g] of Object.entries(groups)) for (const r of g.rooms ?? []) home.set(r, key);
  /** Whether a group, or one round it, is what the search asks for: then all in it stays. */
  const named = (key: string | undefined, seen = 0): boolean => key !== undefined && groups[key] !== undefined && seen < 32 && ((words.length > 0 && words.every((w) => groups[key]!.name.toLowerCase().includes(w))) || named(groups[key]!.within, seen + 1));
  const homeOf = (row: RoomListRow): string | undefined => (row.key === null ? undefined : home.get(row.key));
  const fits = new Set(inOrder(rooms).flatMap(({ row, text }) => (words.every((w) => text.includes(w)) || named(homeOf(row)) ? [row.id] : [])));
  const hosts = new Set(rooms.flatMap((r) => (!r.platform && fits.has(r.id) ? [r.id] : [])));
  const inside = new Map<string | undefined, RoomListRow[]>();
  const platforms = new Map<string, RoomListRow[]>();
  const add = <K>(to: Map<K, RoomListRow[]>, key: K, row: RoomListRow): void => {
    const list = to.get(key);
    if (list) list.push(row);
    else to.set(key, [row]);
  };
  for (const { row } of inOrder(rooms)) {
    const key = homeOf(row);
    // One that was put in a group which its room isn't in stands there.
    if (row.platform && row.within !== null && hosts.has(row.within) && (key === undefined || key === home.get(row.within))) add(platforms, row.within, row);
    else if (fits.has(row.id)) add(inside, key, row);
  }
  const within = new Map<string | undefined, string[]>();
  for (const [key, g] of Object.entries(groups)) {
    const round = g.within !== undefined && groups[g.within] ? g.within : undefined;
    within.set(round, [...(within.get(round) ?? []), key]);
  }
  const putRoom = (r: RoomListRow, depth: number): void => void out.push(line(r, depth), ...(platforms.get(r.id) ?? []).map((p) => line(p, depth + 1)));
  const all = (key: string, seen: ReadonlySet<string> = new Set()): RoomListRow[] => (seen.has(key) ? [] : [...(inside.get(key) ?? []).flatMap((r) => [r, ...(platforms.get(r.id) ?? []).filter((p) => homeOf(p) === key)]), ...(within.get(key) ?? []).flatMap((k) => all(k, new Set([...seen, key])))]);
  const out: ListLine[] = [];
  const put = (key: string, depth: number): void => {
    const has = all(key);
    if (!has.length || depth > 32) return;
    const isOpen = words.length > 0 || open.has(key);
    out.push({ kind: 'group', id: key, name: groups[key]!.name, rooms: has, open: isOpen, depth });
    if (!isOpen) return;
    for (const k of byNameOf(within.get(key) ?? [], groups)) put(k, depth + 1);
    for (const r of inside.get(key) ?? []) putRoom(r, depth + 1);
  };
  for (const k of byNameOf(within.get(undefined) ?? [], groups)) put(k, 0);
  for (const r of inside.get(undefined) ?? []) putRoom(r, 0);
  return out;
}
const byNameOf = (keys: readonly string[], groups: Groups): string[] => [...keys].sort((a, b) => byName.compare(groups[a]!.name, groups[b]!.name));

/** The groups round a room, the innermost first. */
export function groupsRound(groups: Groups, room: string): readonly string[] {
  const out: string[] = [];
  let at = Object.keys(groups).find((k) => groups[k]!.rooms?.includes(room));
  while (at !== undefined && groups[at] && !out.includes(at)) {
    out.push(at);
    at = groups[at]!.within;
  }
  return out;
}

/** What a way in is called in the list: the room it leads into, else that it is marked, or built with no room behind it. */
export function wayWords(l: Pick<LinkView, 'names' | 'planned'>): string {
  const t = TEXT.interior;
  const into = l.names.find((n) => n !== null);
  return `${into ? t.entrance.into(into) : t.entrance.noRoom}${l.planned ? ` · ${t.roomsList.marked}` : ''}`;
}

// ------------------------------------------------------------------ the list

/** Kept while the window is open: whether the list is sorted by cost, and which groups are open. */
let byCost = false;
const opened = new Set<string>();

interface Row {
  readonly root: HTMLElement;
  readonly chevron: HTMLButtonElement;
  readonly name: HTMLElement;
  readonly kind: HTMLElement;
  readonly area: HTMLElement;
  readonly mark: HTMLElement;
  readonly stand: HTMLButtonElement;
  /** Which way the chevron points now. */
  down: boolean | null;
}
type Naming = { readonly kind: 'group' | 'room'; readonly id: string };

const quiet = (e: Event): void => e.preventDefault();

export class RoomsList implements InteriorPanel {
  readonly element = el('div', 'rooms-list room-list');
  private readonly search = el('input');
  private readonly steps: FloorSteps;
  private readonly scroll = el('div', 'rows');
  private readonly tall = el('div', 'tall');
  private readonly message = el('p', 'message');
  /** That the rooms can't be changed here, over the list for as long as the ship is open. */
  private readonly locked = el('p', 'message');
  private readonly made = new Map<string, Row>();
  private lines: readonly ListLine[] = [];
  /** What has its name open for typing: its row stays while it is, in sight or not. */
  private naming: Naming | null = null;
  private readonly field: TypedField<string>;
  private readonly seen: ResizeObserver | null;
  private host: DocumentHost;
  private readonly byCost: Check;
  /** Each room's bytes, asked for only while the list is sorted by them. */
  private bytes: ReadonlyMap<string, number> = new Map();
  private lifts: readonly api.LiftDependents[] = [];
  private readonly costs: Follower<'roomCosts'>;
  private readonly liftsOf: Follower<'lifts'>;
  private readonly joints: ReturnType<typeof Joints.hold>;
  private readonly offs: readonly (() => void)[];
  /** The room lit up in the list, as the view or a row points at it. */
  private hot: string | null = null;

  constructor(private readonly d: InteriorDeps) {
    this.host = d.host();
    const [t, r] = [TEXT.interior.rooms, TEXT.interior.roomsList];
    this.search.type = 'search';
    this.search.placeholder = r.search;
    this.search.setAttribute('aria-label', r.search);
    this.search.addEventListener('input', () => {
      this.scroll.scrollTop = 0;
      this.sort();
    });
    this.scroll.setAttribute('role', 'tree');
    this.scroll.setAttribute('aria-label', t.list);
    this.scroll.setAttribute('aria-multiselectable', 'true');
    this.scroll.tabIndex = 0;
    this.scroll.append(this.tall);
    this.scroll.addEventListener('scroll', () => this.draw());
    this.scroll.addEventListener('keydown', (e) => this.key(e));
    // A row may be drawn anew between press and release, so the list takes the clicks for all of them.
    const at = (e: Event): ListLine | null => {
      const id = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-line]')?.dataset.line : undefined;
      return id === undefined ? null : (this.lines.find((l) => l.id === id) ?? null);
    };
    this.tall.addEventListener('click', (e) => {
      const l = at(e);
      if (l && l.id !== this.naming?.id) this.pick(l, e.shiftKey || e.ctrlKey || e.metaKey);
    });
    this.tall.addEventListener('dblclick', (e) => {
      const l = at(e);
      if (l && (l.kind === 'room' || l.kind === 'group') && l.id !== this.naming?.id) this.open({ kind: l.kind, id: l.id });
    });
    this.tall.addEventListener('pointerover', (e) => {
      const l = at(e);
      d.held.pointRoom(l?.kind === 'room' ? l.row.id : l?.kind === 'way' ? (l.link.rooms.find((x) => x !== null) ?? null) : null);
    });
    this.tall.addEventListener('pointerleave', () => d.held.pointRoom(null));
    this.field = new TypedField<string>({ take: (text, of) => this.take(text, of) });
    this.field.input.setAttribute('aria-label', TEXT.interior.room.name);
    this.field.input.addEventListener('blur', () => this.closeName());
    this.seen = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => this.draw());
    this.seen?.observe(this.scroll);
    this.costs = new Follower<'roomCosts'>({
      host: () => d.host(),
      ask: () => (byCost ? { kind: 'roomCosts' } : null),
      got: (c) => {
        this.bytes = new Map(c.flatMap((x) => (x.room === null ? [] : [[x.room, x.bytes] as const])));
        this.sort();
      },
    });
    this.liftsOf = new Follower<'lifts'>({
      host: () => d.host(),
      ask: () => ({ kind: 'lifts' }),
      got: (found) => {
        this.lifts = found;
        this.sort();
      },
    });
    this.byCost = new Check(t.byCost, (on) => {
      byCost = on;
      this.costs.changed();
      this.sort();
    }, t.byCostTip);
    this.byCost.show(byCost);
    this.steps = new FloorSteps(d);
    this.joints = Joints.hold(d, () => this.sort());
    this.offs = [d.ctx.view.onUnits(() => this.draw()), d.held.onChange(() => this.light()), () => this.joints.drop()];
    this.element.append(this.locked, this.search, this.steps.element, this.byCost.element, this.scroll, this.message);
    this.costs.changed();
    this.liftsOf.changed();
    this.sort();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (this.d.host() !== this.host) {
      // Another design is open: a name typed for the one before isn't entered into it.
      this.host = this.d.host();
      this.field.revert();
      this.search.value = '';
      this.lifts = [];
      opened.clear();
    }
    this.joints.joints.update(what);
    if (what.has('view') || what.has('floor')) this.steps.show();
    if (what.has('view')) {
      this.costs.changed();
      this.liftsOf.changed();
    }
    const active = what.has('rooms') ? this.d.state.activeRoom : null;
    // A room picked in the view is shown in the list, its group with it.
    const round = [active, active === null ? null : (this.d.state.row(active)?.within ?? null)].flatMap((id) => (id === null ? [] : groupsRound(this.groups(), id))).filter((k) => !opened.has(k));
    for (const k of round) opened.add(k);
    // Groups come with a step, and the list of rooms a moment after it.
    if (what.has('view') || what.has('design') || round.length) this.sort();
    else if (what.has('rooms') || what.has('floor') || what.has('link')) this.draw();
    if (active !== null) this.reveal(active);
  }

  /** Opens the name of the picked room for typing in its row. */
  rename(): void {
    const id = this.d.state.activeRoom;
    if (id !== null) this.open({ kind: 'room', id });
  }

  dispose(): void {
    this.field.enter();
    this.d.held.pointRoom(null);
    for (const off of this.offs) off();
    this.costs.stop();
    this.liftsOf.stop();
    this.seen?.disconnect();
    this.element.remove();
  }

  private groups(): Groups {
    return groupsOf(this.d.host().companion);
  }

  // ------------------------------------------------------------------ which rows there are

  private sort(): void {
    const { view, failed } = this.d.state;
    const [t, r] = [TEXT.interior.rooms, TEXT.interior.roomsList];
    const locked = roomsLocked(this.d.host().companion);
    setText(this.locked, locked ?? '');
    this.locked.hidden = locked === null;
    const search = this.search.value;
    const rooms = view ? roomLines(view.rooms, this.groups(), search, opened, byCost ? this.bytes : undefined) : [];
    this.lines = [...rooms, ...this.waysIn(view, search)];
    this.byCost.element.hidden = (view?.rooms.length ?? 0) < 2 && !byCost;
    const none = (): string => (partRows(this.d.host().design).some((p) => p.type === api.PART_TYPES.Mesh) ? t.noneButMeshes : '');
    const message = failed ?? (!view ? t.reading : view.rooms.length === 0 ? none() : this.lines.length === 0 ? r.noMatch : '');
    setText(this.message, message);
    this.message.hidden = message === '';
    // A handful of rooms needs no search; one with words in it stays.
    this.search.hidden = (view?.rooms.length ?? 0) < 8 && search === '';
    this.scroll.hidden = this.lines.length === 0;
    this.tall.style.height = `${this.lines.length * ROW_PX}px`;
    this.draw();
  }

  /** The ways in and the lifts, each under its heading. An empty ship has neither. */
  private waysIn(view: RoomsView | null, search: string): readonly ListLine[] {
    if (!view?.rooms.length) return [];
    const [t, f] = [TEXT.interior.roomsList, TEXT.interior.floors];
    const words = wordsOf(search);
    const fits = (text: string): boolean => words.every((w) => text.toLowerCase().includes(w));
    const all = this.joints.joints.all;
    const ways = (all ?? []).filter((l) => l.kind === 'entrance' && fits(wayWords(l)));
    const host = this.d.host();
    const lifts = this.lifts.flatMap((lift): ListLine[] => {
      const name = nameIn(host.companion, lift.lift) ?? labelOf(host, lift.lift);
      return name === null || !fits(name) ? [] : [{ kind: 'lift', id: `lift ${lift.lift}`, lift, name }];
    });
    return [
      ...(ways.length || (all && !words.length) ? [{ kind: 'head', id: 'head ways', words: t.waysIn } as const] : []),
      ...(all && !ways.length && !words.length ? [{ kind: 'none', id: 'none ways', words: t.noWayIn } as const] : []),
      ...ways.map((link) => ({ kind: 'way', id: `way ${link.key}`, link }) as const),
      ...(lifts.length ? [{ kind: 'head', id: 'head lifts', words: f.lifts } as const, ...lifts] : []),
    ];
  }

  // ------------------------------------------------------------------ drawing

  /** Makes the rows in sight and lets the others go. Each stands at its own height, so none is ever moved in the page. */
  private draw(): void {
    const { state } = this.d;
    const { first, last } = rowsInSight({ scrollTop: this.scroll.scrollTop, viewPx: this.scroll.clientHeight || 480, rowPx: ROW_PX, count: this.lines.length, extra: EXTRA });
    const wanted = new Set<HTMLElement>();
    const picked = new Set(state.rooms);
    const put = (i: number): void => {
      const l = this.lines[i]!;
      const row = this.rowOf(l);
      wanted.add(row.root);
      row.root.style.top = `${i * ROW_PX}px`;
      if (row.root.parentElement !== this.tall) this.tall.append(row.root);
      this.fill(row, l, picked);
    };
    for (let i = Math.max(0, first); i <= Math.min(last, this.lines.length - 1); i++) put(i);
    if (this.naming !== null) {
      const at = this.lines.findIndex((l) => l.id === this.naming!.id);
      // It was deleted, or the search leaves it out, while its name was open.
      if (at < 0) this.closeName();
      else if (at < first || at > last) put(at);
    }
    for (const root of [...this.tall.children]) if (!wanted.has(root as HTMLElement)) root.remove();
    for (const [id, row] of this.made) if (!wanted.has(row.root)) this.made.delete(id);
  }

  private rowOf(l: ListLine): Row {
    const had = this.made.get(l.id);
    if (had) return had;
    const { id } = l;
    const small = (cls: string, run: () => void): HTMLButtonElement => {
      const b = button('', run, cls);
      b.tabIndex = -1; // the list's own keys, and the card, have it
      // It picks nothing and opens no name.
      for (const type of ['click', 'dblclick'] as const) b.addEventListener(type, (e) => e.stopPropagation());
      return b;
    };
    const stand = small('stand', () => standInRoom(this.d, id));
    if (l.kind === 'room') stand.append(icon('person'));
    const row: Row = { root: el('div', 'room-row'), chevron: small('chevron', () => this.turn(id)), name: el('span', 'name'), kind: el('span', 'kind'), area: el('span', 'area'), mark: el('span', 'glyph'), stand, down: null };
    row.root.id = `room-row-${id.replace(/\s/g, '-')}`;
    row.root.dataset.line = id;
    row.root.dataset.kind = l.kind;
    if (l.kind === 'room') row.root.dataset.room = id;
    row.root.setAttribute('role', l.kind === 'head' || l.kind === 'none' ? 'presentation' : 'treeitem');
    row.root.append(row.chevron, row.name, row.kind, row.mark, row.area, row.stand);
    this.made.set(id, row);
    return row;
  }

  private fill(row: Row, l: ListLine, picked: ReadonlySet<RoomId>): void {
    const { state } = this.d;
    const [t, r] = [TEXT.interior.rooms, TEXT.interior.roomsList];
    const { root } = row;
    const depth = l.kind === 'group' || l.kind === 'room' ? l.depth : 0;
    root.style.paddingLeft = `${4 + depth * STEP_PX}px`;
    row.chevron.hidden = l.kind !== 'group';
    row.stand.hidden = l.kind !== 'room' || l.row.plan === null;
    const say = (name: string, kind = '', area = '', worst: Worst = null, title = name): void => {
      if (l.id !== this.naming?.id) setText(row.name, name);
      setText(row.kind, kind);
      setText(row.area, area);
      row.mark.className = worst === null ? 'glyph' : `glyph ${worst === 'error' ? 'problem' : worst}`;
      row.mark.hidden = worst === null;
      if (worst !== null) row.mark.setAttribute('aria-label', t.wrong);
      root.title = title;
    };
    let on = false;
    let active = false;
    if (l.kind === 'room') {
      const x = l.row;
      on = picked.has(x.id);
      active = state.activeRoom === x.id;
      root.classList.toggle('elsewhere', !state.atFloor(x.id));
      const kind = x.kind === 'corridor' ? t.corridor : x.kind === 'look-only' ? t.lookOnly : null;
      const wrong = x.worst === null ? [] : (state.view?.problems.filter((p) => p.rooms.includes(x.id)).map((p) => p.words) ?? []);
      say(x.name, [x.apart, kind].filter((k) => k !== null).join(' · '), x.plan ? areaWords(x.plan.areaFt2, this.d.ctx.units()) : '', x.worst,
        [x.apart === null ? x.name : `${x.name}: ${x.apart}`, ...wrong.slice(0, 3), ...(wrong.length > 3 ? [TEXT.interior.problems.more(wrong.length - 3)] : []), r.renameTip].join('\n'));
      row.stand.title = TEXT.interior.stand.standIn(x.name);
      row.stand.setAttribute('aria-label', row.stand.title);
    } else if (l.kind === 'group') {
      on = l.rooms.every((x) => picked.has(x.id));
      say(l.name, String(l.rooms.length), '', l.open ? null : worstOf(l.rooms), `${r.group(l.name, l.rooms.length)}\n${r.renameTip}`);
      root.setAttribute('aria-expanded', String(l.open));
      if (row.down !== l.open) {
        row.down = l.open;
        row.chevron.replaceChildren(icon(l.open ? 'chevron-down' : 'chevron-right'));
      }
      row.chevron.title = l.open ? r.close : r.open;
      row.chevron.setAttribute('aria-label', row.chevron.title);
    } else if (l.kind === 'way') {
      on = state.link === l.link.key;
      say(wayWords(l.link), '', '', l.link.gap ? 'error' : l.link.planned ? 'warning' : null);
    } else if (l.kind === 'lift') {
      const f = TEXT.interior.floors;
      on = state.link !== null && this.liftLink(l.lift.lift) === state.link;
      say(l.lift.berths + l.lift.stations > 0 ? f.lift(l.name, l.lift.berths, l.lift.stations) : f.liftNone(l.name));
    } else say(l.words);
    root.classList.toggle('on', on);
    root.classList.toggle('active', active);
    root.classList.toggle('hot', l.id === this.hot);
    if (l.kind !== 'head' && l.kind !== 'none') root.setAttribute('aria-selected', String(on));
    if (active) this.scroll.setAttribute('aria-activedescendant', root.id);
  }

  /** The room that is pointed at, in the view or here, is lit in the list: two rows change, whatever the list's length. */
  private light(): void {
    const { over, overRoom } = this.d.held;
    const now = overRoom ?? (over === null ? null : typeof over.room === 'number' ? `read:${over.room}` : over.room);
    if (now === this.hot) return;
    for (const [id, on] of [[this.hot, false], [now, true]] as const) if (id !== null) this.made.get(id)?.root.classList.toggle('hot', on);
    this.hot = now;
  }

  // ------------------------------------------------------------------ acting

  private liftLink(part: number): string | undefined {
    return Object.entries(this.d.host().companion.rooms?.links ?? {}).find(([, x]) => x.part === part)?.[0];
  }
  /** Picks what a row stands for; the cut goes to a room's floor (InteriorState). A way in and a lift open on the card. */
  private pick(l: ListLine, add: boolean): void {
    const { state, ctx } = this.d;
    if (l.kind === 'room') {
      state.pickRooms([l.row.id], add ? 'toggle' : 'only');
      // The room as a whole, also when a thing of it was picked in the view.
      this.d.held.pick(null);
    }
    else if (l.kind === 'group') {
      const ids = l.rooms.map((x) => x.id);
      state.pickRooms(ids, !add ? 'only' : ids.every((id) => state.rooms.includes(id)) ? 'toggle' : 'add');
    } else if (l.kind === 'way') {
      const room = l.link.rooms.find((x) => x !== null);
      if (room) state.pickRooms([room]);
      state.pickLink(l.link.key);
    } else if (l.kind === 'lift') {
      const link = this.liftLink(l.lift.lift);
      if (link !== undefined) state.pickLink(link);
      else ctx.selection.set([l.lift.lift]);
    }
  }
  /** Opens a group, or closes it. */
  private turn(key: string): void {
    if (!opened.delete(key)) opened.add(key);
    this.sort();
  }

  private key(e: KeyboardEvent): void {
    if (e.target !== this.scroll || e.ctrlKey || e.altKey || e.metaKey) return;
    // While something moves in the view or a tool is open the keys are for that, though the row that was clicked before still has the focus.
    if (this.d.ctx.view.busy() || this.d.held.holding || this.d.state.tool !== null) return;
    const stops = this.lines.filter((l) => l.kind === 'room' || l.kind === 'group');
    const active = this.d.state.activeRoom;
    const now = Math.max(stops.findIndex((x) => x.id === this.at), stops.findIndex((x) => x.id === active && this.at === null));
    const here = stops[now];
    // Clicked, the list leaves Home to the view.
    if (e.key === 'Home' && pressed(this.scroll)) return;
    const to = { ArrowDown: now + 1, ArrowUp: now < 0 ? stops.length - 1 : now - 1, Home: 0, End: stops.length - 1 }[e.key];
    if (to !== undefined) {
      const x = stops[Math.min(Math.max(to, 0), stops.length - 1)];
      if (x) {
        this.pick(x, false);
        this.at = x.id;
        this.reveal(x.id);
      }
    } else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && here?.kind === 'group') {
      if (here.open !== (e.key === 'ArrowRight')) this.turn(here.id);
    } else if (e.key === 'Enter' || e.key === RENAME_KEY) {
      if (here?.kind === 'group') this.open({ kind: 'group', id: here.id });
      else this.rename();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
  /** The row the list's own keys are on; null: that of the active room. */
  private at: string | null = null;

  /** Scrolls just far enough to show a row, when it isn't in sight. */
  private reveal(id: string): void {
    if (id !== this.at) this.at = null;
    const i = this.lines.findIndex((x) => x.id === id);
    if (i < 0) return;
    const [top, high] = [i * ROW_PX, this.scroll.clientHeight];
    if (top < this.scroll.scrollTop) this.scroll.scrollTop = top;
    else if (high > 0 && top + ROW_PX > this.scroll.scrollTop + high) this.scroll.scrollTop = top + ROW_PX - high;
  }

  // ------------------------------------------------------------------ a name in place

  /** Names what is open: a room, or a group. */
  private take(text: string, of: string): string | null {
    if (!Object.hasOwn(this.groups(), of)) return renameRoom(this.d, of, text, () => this.sort());
    const name = text.trim();
    if (name === '') return TEXT.interior.roomsList.noName;
    const host = this.d.host();
    void commitEditsOrReport(host, TEXT.interior.roomsList.label.name, () => api.handEdits([api.setGroup(of, { name })], host.companion), this.d.ctx.status).then(() => this.sort());
    return null;
  }

  private open(n: Naming): void {
    const name = n.kind === 'room' ? this.d.state.row(n.id)?.name : this.groups()[n.id]?.name;
    if (name === undefined) return;
    this.closeName();
    this.naming = n;
    this.draw();
    const row = this.made.get(n.id);
    if (!row) {
      this.naming = null;
      return;
    }
    this.field.show(name, n.id);
    row.name.replaceChildren(this.field.element);
    this.reveal(n.id);
    this.field.focus();
  }

  /** The field was left: what was typed is entered already, and a name that can't be used is said where it can still be read. */
  private closeName(): void {
    const n = this.naming;
    if (n === null) return;
    this.naming = null;
    if (this.field.typing) {
      const why = n.kind === 'room' ? nameRefused(this.d, n.id, this.field.input.value) : TEXT.interior.roomsList.noName;
      if (why !== null) this.d.ctx.status(why, 'problem');
      this.field.revert();
    }
    const row = this.made.get(n.id);
    this.field.element.remove();
    // The name as typed: the list has it once the step is made, and it goes back when it is called off.
    if (row) row.name.textContent = this.field.input.value.trim() || (n.kind === 'room' ? (this.d.state.row(n.id)?.name ?? '') : (this.groups()[n.id]?.name ?? ''));
  }
}

/** The steps to the next floor there is, up and down, and the ship uncut: what Page Up and Page Down do, for whoever looks for a button. */
class FloorSteps {
  readonly element = el('div', 'seg');
  private readonly up: HTMLButtonElement;
  private readonly down: HTMLButtonElement;
  private readonly whole: HTMLButtonElement;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.floors;
    const { state, ctx } = d;
    this.up = button('▲', () => void ctx.actions.run('floor.up', ctx.view.mode));
    this.down = button('▼', () => void ctx.actions.run('floor.down', ctx.view.mode));
    for (const [b, action, label] of [[this.up, 'floor.up', t.up], [this.down, 'floor.down', t.down]] as const) {
      b.setAttribute('aria-label', label);
      ctx.keyTip(b, () => [label, ...ctx.keymap().filter((k) => k.action === action && k.chords.length > 0).map((k) => shownOf(k, undefined, ctx.keymap()))].join('\n'));
    }
    this.whole = button(t.whole, () => state.showFloor(null));
    this.whole.title = t.wholeTip;
    for (const b of [this.up, this.down, this.whole]) b.addEventListener('mousedown', quiet);
    this.element.append(this.up, this.down, this.whole);
    this.show();
  }
  show(): void {
    const { floors, floor, hasFloors } = this.d.state;
    this.element.hidden = !hasFloors;
    this.whole.disabled = floor === null;
    this.up.disabled = floor !== null && !floors.some((f) => f.z > floor + SAME_FLOOR_FT);
    this.down.disabled = floor !== null && !floors.some((f) => f.z < floor - SAME_FLOOR_FT);
  }
}
