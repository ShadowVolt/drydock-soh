// SPDX-License-Identifier: MIT
// The card's "Connections": each joint and lift of the room, what came apart, why, and the ways to mend it; and the linked copies that follow it. A door picked in the view, or a
// way in or a lift picked in the list, stands alone on the card in the same words, with no room picked or beside one it isn't of (JointCard).
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type LinkView, type RoomId, type RoomListRow } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import { foldedAway } from '../costs';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { button } from '../fields';
import { Follower } from '../follow';
import { Joints, linkRecord, madeOf } from '../joint-record';
import { commitRooms } from '../room-edits';
import type { InteriorChange } from '../state';
import type { CardRow, MakeRow } from './card-row';
import { KeptParts } from './card-yours';
import { JointRow } from './joint-row';
import { LiftBody } from './lift-body';
import { waysInto } from './ways-into';

/** The rows of some joints, the picked one open. */
class JointRows {
  readonly element = el('div', 'joint-panel');
  private readonly lift: LiftBody;
  private readonly rows = new Map<string, JointRow>();

  constructor(private readonly d: InteriorDeps, joints: Joints) {
    this.lift = new LiftBody(d, joints);
  }
  /** `room`: the one they are seen from. */
  show(links: readonly LinkView[], room: RoomId | null, open: (l: LinkView) => boolean): void {
    const { state } = this.d;
    syncChildren(this.element, links.map((l) => {
      let r = this.rows.get(l.key);
      if (!r) this.rows.set(l.key, (r = new JointRow(this.d, this.lift, (key) => state.pickLink(state.link === key ? null : key))));
      r.show(l, room, open(l));
      return r.el;
    }));
    for (const key of [...this.rows.keys()]) if (!links.some((l) => l.key === key)) this.rows.delete(key);
  }
  dispose(): void {
    this.lift.dispose();
    this.element.remove();
  }
}

/** The links of one room with what mends a gap, which the ship's list leaves out. */
class LinksOf {
  private readonly follower: Follower<'links'>;
  private asked: RoomId | null = null;
  private got: { readonly room: RoomId; readonly links: readonly LinkView[] } | null = null;

  constructor(d: InteriorDeps, private readonly joints: Joints, came: () => void) {
    this.follower = new Follower<'links'>({
      host: () => d.host(),
      ask: () => (this.asked === null ? null : { kind: 'links', room: roomRefOf(this.asked) }),
      got: (links) => {
        this.got = this.asked === null ? null : { room: this.asked, links };
        came();
      },
    });
  }
  ask(room: RoomId | null, again: boolean): void {
    if (!again && room === this.asked) return;
    this.asked = room;
    if (this.got?.room !== room) this.got = null;
    this.follower.changed();
  }
  /** Until the room's own answer is here, the ship's list has them without the offers. */
  of(room: RoomId): readonly LinkView[] {
    return this.got?.room === room ? this.got.links : (this.joints.all ?? []).filter((l) => l.rooms.includes(room));
  }
  stop(): void {
    this.follower.stop();
  }
}

/** The copies linked to a room, by key. */
const copiesOf = (d: InteriorDeps, room: RoomId): readonly string[] => (isFound(room) || !d.host().companion.rooms?.rooms[room] ? [] : api.linkedWith(d.host().companion, room));

/** So many are named; a city's hundreds are only counted. */
const NAMED = 6;

/** What the closed row says: what came apart first, else where the ways lead; null with nothing at all. */
export function joinedWords(room: RoomId, links: readonly LinkView[], copies: number): string | null {
  const t = TEXT.interior.card.joined;
  if (!links.length && !copies) return null;
  const apart = links.filter((l) => l.gap !== null).length;
  const ways = links.some((l) => l.gap === null && l.kind !== 'window' && !l.planned) ? waysInto(room, links) : '';
  return [apart ? `${t.apart(apart)}.` : '', ways, copies ? `${t.linked(copies)}.` : ''].filter(Boolean).join(' ') || t.more(links.length);
}

class JoinedRow implements CardRow {
  readonly id = 'joined';
  readonly element = el('div');
  private readonly held: ReturnType<typeof Joints.hold>;
  private readonly links: LinksOf;
  private readonly rows: JointRows;
  private readonly copies = el('div', 'linked');
  private readonly copyNames = el('span', 'with');
  private readonly names = new Map<string, HTMLButtonElement>();
  private readonly copyMore = el('span', 'name');

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    this.held = Joints.hold(d, () => this.draw());
    this.links = new LinksOf(d, this.held.joints, () => this.draw());
    this.rows = new JointRows(d, this.held.joints);
    const t = TEXT.interior.card.joined;
    const unlink = button(t.unlink, () => {
      const rooms = d.state.rooms.filter((id) => copiesOf(d, id).length);
      if (rooms.length) void commitRooms(d, TEXT.interior.hands.label.unlink(rooms.length), rooms, [api.unlinkRooms(rooms.map(roomRefOf))]);
    });
    unlink.title = t.unlinkTip;
    const word = el('span', 'name', t.linkedTo);
    this.copies.title = t.linkedTip;
    this.copies.append(word, this.copyNames, this.copyMore, unlink);
    this.element.append(this.copies, this.rows.element);
    this.links.ask(d.state.activeRoom, false);
    this.draw();
  }
  says(room: RoomListRow): string | null {
    return joinedWords(room.id, this.links.of(room.id), copiesOf(this.d, room.id).length);
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.joints.update(what);
    this.links.ask(this.d.state.activeRoom, what.has('design'));
    this.draw();
  }
  dispose(): void {
    this.links.stop();
    this.rows.dispose();
    this.held.drop();
    this.element.remove();
  }

  private draw(): void {
    const { state } = this.d;
    const room = state.activeRoom;
    if (room !== null && !foldedAway(this.element)) {
      this.rows.show(this.links.of(room), room, (l) => l.key === state.link);
      const all = copiesOf(this.d, room);
      this.showCopies(all.slice(0, NAMED));
      setText(this.copyMore, all.length > NAMED ? TEXT.interior.card.joined.linkedMore(all.length - NAMED) : '');
      this.copies.hidden = all.length === 0;
    }
    this.again();
  }
  /** Each by its name: pointed at it lights up in the view, and a click goes to it. */
  private showCopies(keys: readonly string[]): void {
    const { state, held } = this.d;
    const rooms = this.d.host().companion.rooms?.rooms ?? {};
    for (const key of [...this.names.keys()]) if (!keys.includes(key)) this.names.delete(key);
    syncChildren(this.copyNames, keys.map((key) => {
      let b = this.names.get(key);
      if (!b) {
        b = button('', () => {
          held.pointRoom(null);
          state.pickRooms([key]);
        });
        b.addEventListener('pointerenter', () => held.pointRoom(key));
        b.addEventListener('pointerleave', () => held.pointRoom(null));
        this.names.set(key, b);
      }
      const row = state.row(key);
      setText(b, row?.apart ? `${rooms[key]?.name ?? ''} (${row.apart})` : (rooms[key]?.name ?? ''));
      return b;
    }));
  }
}
export const joinedRow: MakeRow = (d, again) => new JoinedRow(d, again);

/** One joint alone: that of a picked door or another part Drydock keeps for it, or the picked one when it is of no picked room. */
export class JointCard implements InteriorPanel {
  readonly element = el('div', 'joint-card');
  private readonly held: ReturnType<typeof Joints.hold>;
  private readonly links: LinksOf;
  private readonly rows: JointRows;
  private readonly kept: KeptParts;
  /** The joint was picked after the rooms: it stands beside them until other rooms are. */
  private latest = true;
  private readonly offPick: () => void;

  constructor(private readonly d: InteriorDeps) {
    this.held = Joints.hold(d, () => this.draw());
    this.links = new LinksOf(d, this.held.joints, () => this.draw());
    this.rows = new JointRows(d, this.held.joints);
    this.kept = new KeptParts(d, () => {
      const l = this.joint();
      return l ? [l.key] : [];
    }, () => undefined);
    this.element.append(this.rows.element, this.kept.element);
    this.offPick = d.ctx.selection.onChange(() => {
      this.kept.update(new Set(['rooms']));
      this.draw();
    });
    this.draw();
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.joints.update(what);
    if (what.has('link')) this.latest = true;
    // With a new list a found room only got its own name: nobody picked another.
    else if (what.has('rooms') && !what.has('view')) this.latest = false;
    this.kept.update(what);
    this.draw(what.has('design'));
  }
  dispose(): void {
    this.offPick();
    this.links.stop();
    this.kept.dispose();
    this.rows.dispose();
    this.held.drop();
    this.element.remove();
  }

  private joint(): LinkView | null {
    const { state, ctx } = this.d;
    const all = this.held.joints.all ?? [];
    const [id, more] = ctx.selection.ids;
    if (id !== undefined) {
      return more !== undefined || state.rooms.length ? null : (all.find((l) => {
        const r = linkRecord(this.d, l.key);
        return l.part === id || (r !== undefined && (r.parts.some((p) => p.part === id) || madeOf(r).stops.some((s) => s.door === id)));
      }) ?? null);
    }
    const l = this.latest ? this.held.joints.one(state.link) : null;
    return l && (state.activeRoom === null || !l.rooms.includes(state.activeRoom)) ? l : null;
  }
  private draw(again = false): void {
    const l = this.joint();
    this.element.hidden = !l;
    const room = l?.rooms.find((r) => r !== null) ?? null;
    this.links.ask(room, again);
    if (!l) return;
    const own = room === null ? l : (this.links.of(room).find((x) => x.key === l.key) ?? l);
    this.rows.show([own], room, () => true);
  }
}
