// SPDX-License-Identifier: MIT
// The Unit Orders window (the game's AuUnitOrders): everyone aboard, a few groups of them, and the unit orders of the least set. The
// game selects by clicks; here Enter on Select picks the row under the cursor, and an order button gives the order to those picked,
// or to the row under the cursor where nobody is. So one is Down, Right, Enter, and all are Right, Enter.
import type { PreviewPerson, PreviewUnitOrder } from '@drydock-soh/core-rs';
import { TEXT } from '../../shared/text';
import { doingText } from './crew-list';
import { OrderWindow, stepped, type OrderModel, type OrderWindowDeps } from './order-window';

const BUTTONS = ['select', 'stations', 'goToRoom', 'stay', 'takeCon', 'releaseCon'] as const;
type Button = (typeof BUTTONS)[number];
const GROUPS = ['everyone', 'officers', 'crew', 'troops', 'passengers', 'nobody'] as const;
type Group = (typeof GROUPS)[number];
type Role = PreviewPerson['role'];
const GROUP_ROLE: Readonly<Partial<Record<Group, Role>>> = Object.freeze({ officers: 'officer', crew: 'crew', troops: 'troop', passengers: 'passenger' });
const ROLES: readonly Role[] = ['officer', 'crew', 'troop', 'passenger'];

/** By the game's name for them, with their short rank. */
export const personName = (p: Pick<PreviewPerson, 'name'>): string => p.name;

export interface UnitWindowDeps extends OrderWindowDeps {
  send(who: readonly number[], order: PreviewUnitOrder): void;
  name(part: number): string;
}

export class UnitWindow extends OrderWindow {
  private button: Button = 'select';
  /** The row the user went to: a group, or a person by their place in the crew list; null until then. */
  private at: Group | number | null = null;
  private readonly picked = new Set<number>();
  private people: readonly PreviewPerson[] = [];
  private rooms: readonly string[] = [];
  /** The room under the cursor while Go To Room asks which. */
  private room: number | null = null;

  constructor(private readonly u: UnitWindowDeps) {
    super(u, 'units');
  }

  /**
   * The row under the cursor. Until the user goes to one it is everyone, but the officers for the con: given to the others, that order takes the place of what
   * they do, here as in the game (DaNpc::TakeOrder, OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:1274-1276, :1484-1493), and the stations stand empty.
   */
  private get cursor(): Group | number {
    return this.at ?? (this.con ? 'officers' : 'everyone');
  }
  private get con(): boolean {
    return this.button === 'takeCon' || this.button === 'releaseCon';
  }

  reset(): void {
    this.button = 'select';
    this.at = null;
    this.picked.clear();
    this.room = null;
  }

  take(rows: readonly PreviewPerson[]): void {
    this.people = [...rows].sort((a, b) => ROLES.indexOf(a.role) - ROLES.indexOf(b.role) || a.number - b.number);
    for (const who of this.picked) if (!rows.some((p) => p.who === who)) this.picked.delete(who);
    if (typeof this.at === 'number' && !rows.some((p) => p.who === this.at)) this.at = null;
    this.draw();
  }

  takeRooms(rooms: readonly string[]): void {
    this.rooms = rooms;
    if (this.room !== null) this.room = Math.min(this.room, rooms.length - 1);
    if (this.room !== null && this.room < 0) this.room = null;
    this.draw();
  }

  override back(): boolean {
    if (this.room === null) return false;
    this.room = null;
    this.draw();
    return true;
  }

  left(): void {
    if (this.back()) return;
    this.choose(-1);
  }

  right(): void {
    if (this.room === null) this.choose(1);
  }

  private choose(by: 1 | -1): void {
    this.button = BUTTONS[stepped(BUTTONS.indexOf(this.button), by, BUTTONS.length)]!;
    this.draw();
  }

  up(): void {
    this.walk(-1);
  }

  down(): void {
    this.walk(1);
  }

  private walk(by: 1 | -1): void {
    if (this.room !== null) this.room = stepped(this.room, by, this.rooms.length);
    else {
      const keys = this.keys();
      this.at = keys[stepped(keys.indexOf(this.cursor), by, keys.length)]!;
    }
    this.draw();
  }

  enter(): void {
    if (this.room !== null) {
      const room = this.rooms[this.room];
      if (room !== undefined) this.give({ kind: 'goToRoom', room });
      this.room = null;
    } else if (this.button === 'select') this.pick();
    else if (this.button !== 'goToRoom') this.give({ kind: this.button });
    else if (this.rooms.length && this.who().length) this.room = 0;
    this.draw();
  }

  clickButton(at: number): void {
    this.button = BUTTONS[at] ?? this.button;
    this.room = null;
    // Select by a click is the click on a row; the button alone only chooses it.
    if (this.button !== 'select') this.enter();
    this.draw();
  }

  clickRow(_list: number, at: number): void {
    if (this.room !== null) {
      this.room = at;
      return this.enter();
    }
    this.at = this.keys()[at] ?? this.at;
    this.pick();
    this.draw();
  }

  /** A group takes the place of what was picked; a person is picked or let go. */
  private pick(): void {
    if (typeof this.cursor === 'number') {
      if (!this.picked.delete(this.cursor)) this.picked.add(this.cursor);
      return;
    }
    this.picked.clear();
    for (const who of this.membersOf(this.cursor)) this.picked.add(who);
  }

  private membersOf(g: Group): number[] {
    return this.people.filter((p) => g === 'everyone' || p.role === GROUP_ROLE[g]).map((p) => p.who);
  }

  /** Who an order goes to now: those picked, else the row under the cursor. */
  who(): number[] {
    const to = this.picked.size ? [...this.picked] : typeof this.cursor === 'number' ? [this.cursor] : this.membersOf(this.cursor);
    return to.sort((a, b) => a - b);
  }

  private give(order: PreviewUnitOrder): void {
    const who = this.who();
    if (who.length) this.u.send(who, order);
  }

  private keys(): (Group | number)[] {
    return [...GROUPS, ...this.people.map((p) => p.who)];
  }

  model(): OrderModel {
    const t = TEXT.preview.orders.units;
    const who = this.who();
    const to = this.people.filter((p) => who.includes(p.who));
    const warnings: string[] = [];
    if (!to.length) warnings.push(!this.people.length ? t.nobodyAboard : this.con && this.cursor === 'officers' ? t.noOfficer : t.selectFirst);
    else {
      if (this.con && !to.some((p) => p.role === 'officer')) warnings.push(t.noOfficer);
      if (this.button === 'stations' && to.every((p) => p.role === 'passenger')) warnings.push(t.passengers);
      if (this.button === 'goToRoom' && !this.rooms.length) warnings.push(t.noRooms);
    }
    const head = [t.selected(this.picked.size)];
    if (this.button !== 'select' && to.length) head.push(t.goesTo(to.length === 1 ? personName(to[0]!) : t.several(to.length)));
    const rows = [
      ...GROUPS.map((g) => ({ text: t.groups[g] })),
      ...this.people.map((p) => ({ text: personName(p), note: [TEXT.preview.crew.role[p.role], p.room, doingText(p, this.u.name)].filter(Boolean).join(', '), picked: this.picked.has(p.who) })),
    ];
    return {
      title: t.title,
      tab: null,
      buttons: BUTTONS.map((b) => t.buttons[b]),
      button: this.room === null ? BUTTONS.indexOf(this.button) : null,
      head,
      lists: [
        this.room === null
          ? { title: t.listTitle, rows, at: this.keys().indexOf(this.cursor), empty: t.nobodyAboard }
          : { title: t.roomsTitle, rows: this.rooms.map((text) => ({ text })), at: this.room, empty: t.noRooms },
      ],
      warnings,
      hint: this.room === null ? t.hint : t.hintRooms,
    };
  }
}
